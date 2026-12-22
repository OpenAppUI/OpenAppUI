//! **`reorderable_column`: a drag-to-reorder list primitive over a
//! `Signal<Vec<T>>`, with a native drag animation.**
//!
//! A reactive drop-in for `for_each` over a `Signal<Vec<T>>` that adds
//! drag-to-reorder: press a row, drag it, and the picked row lifts (soft drop
//! shadow + painted ABOVE its neighbors) and tracks the cursor 1:1 while the
//! neighbors slide to open an insertion gap; on release the backing signal is
//! reordered (`remove(from) + insert(to)`) and the moved row eases from its
//! release position into its final slot. The composed `for_each` then rebuilds
//! the keyed rows in the new order (a pure permutation, 0 mints / 0 removals).
//!
//! # Why this needs the P1 leaf→root drag-source walk
//!
//! `reorderable_column` is a COMPOSED container: it registers its `DragSourceDecl`
//! (`usize` snapshot) + typed `DropDecl<usize>` on its OWN arena id, but the hit
//! leaf at any press point is a DESCENDANT (a `for_each` row wrapper / the
//! caller's `view` leaf), never the container itself. It opts into the P1
//! symmetric (leaf→root) drag-source resolution via
//! [`openapp_widget::DragSourceDecl::composed`], so an ancestor press on its subtree
//! originates ITS drag.
//!
//! # Uniform rows = exact y/row_height bucketing
//!
//! Every row is wrapped to a FIXED height (`row_height`), and the container lays
//! its rows out top-to-bottom starting at local `y = 0` with NO padding, so the
//! drag/drop index is a plain bucket: `floor(local_y / row_height)`, clamped to
//! `[0, len-1]`. Uniform rows are ALSO what let the animation brain compute
//! every row's rest position as `index * row_height` with zero layout access —
//! the drop-settle rebase (below) leans on that.
//!
//! # Animation model — container-as-single-brain + slot-owned `Animated`
//!
//! Each row is wrapped in an internal [`ReorderRowSlot`] that carries a paint
//! [`Widget::mapping`] (`translate(0, offset)`) + a [`Widget::paint_elevation`]
//! raise, and OWNS one `Rc<Animated<f32>>` offset it registers into the shared
//! [`AnimState`] map keyed by its stable `K`. The container is the sole brain:
//! its erased drop-target channel drives every slot's offset from the live
//! cursor —
//!
//! - [`openapp_widget::DropDecl`] (erased) fires on EVERY `DragEvent::Over` with
//!   the target-local cursor: the picked row `snap_to`s the cursor delta (1:1,
//!   no lag) and each neighbor `animate_to`s `±row_height` (EaseOut) to open the
//!   gap at the hover index.
//! - the drag-enter hook marks the pressed row picked (drives the lift shadow via a
//!   reactive `MaybeSignal<Shadow>` + the `paint_elevation` raise).
//! - the drag-leave hook collapses every offset back to rest — the terminal for
//!   Esc-cancel / release-outside / a stray cursor. On a REAL drop it fires
//!   (same frame) just BEFORE the drop handler, which then OVERRIDES it with the
//!   settle.
//! - the drop handler reorders the signal, then rebases every
//!   slot for the settle: because rows are uniform, each key's residual is
//!   `old_index·h + current − new_index·h`, `snap_to`'d then `animate_to(0)`.
//!   Neighbors were already slid to their post-permutation position, so their
//!   residual is ~0 (no jump); only the picked row eases in from the cursor.
//!
//! The whole animation is gated by [`ReorderableColumn::animated`] (default
//! `true`): `.animated(false)` builds a plain row wrapper (no slot, no
//! transform, no shadow) and every drag-anim hook early-returns — a strict
//! behavioral no-op for headless tests / callers that want the snap.
//!
//! The picked row paints ABOVE its neighbors via the framework
//! [`Widget::paint_elevation`] primitive (a stable paint-order sort in
//! `runtime::paint_subtree`) — paint-order only, so layout / hit-test / damage
//! are untouched, exactly right for a transient drag lift.
use openapp_layout::rows::FixedRows;
use openapp_widget::ChildSlot;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::hash::Hash;
use std::marker::PhantomData;
use std::rc::Rc;

use openapp_geo::space::{Local, Point as SpacePoint};
use openapp_geo::{Affine, Alignment, Insets, WidgetId};
type Point = SpacePoint<Local>;
use openapp_paint::Shadow;
use openapp_signals::{Signal, SignalScope, SignalSetFallback};
use openapp_widget::{
    for_each, motion_animated, AlignItems, Animated, DragGhost, FlexDirection, LayoutStyle,
    PaintCtx, Renderable, Sizable, TaffyStyleContribution, Widget, WidgetArena,
};

/// The minimum per-row height `.row_height(..)` clamps to. A row height at or
/// below zero would make the `local_y / row_height` bucket undefined (div-by-
/// zero / NaN); the clamp keeps the bucketing total.
const MIN_ROW_HEIGHT: f32 = 8.0;

/// The rows' geometry in the column's own coordinate space (origin at the top
/// of row 0): uniform bands of `row_height`.
///
/// SINGLE SOURCE OF TRUTH for the bucketing used by the drag-source snapshot
/// (press → `from`), the drop handler (release → `to`), the live per-Over
/// gap/hover index, and the [`openapp_widget::DragSourceDecl`] / [`openapp_widget::DropDecl`] trait bodies —
/// through the item geometry's ONE clamped inverse
/// ([`openapp_widget::ItemGeometry::position_clamped`]): an
/// empty list resolves to no row (`0` at the call sites); a `y` above the
/// first row clamps to `0`; a `y` below the last row clamps to `len-1`.
fn row_geometry(row_height: f32) -> openapp_widget::ItemGeometry {
    openapp_widget::ItemGeometry::uniform(0.0, FixedRows::new(row_height).pitch())
}

/// The NEW index of the item at `old` after a `remove(from) + insert(to)`
/// reorder — the exact permutation the settle rebase reproduces without
/// touching the mutated `Vec`.
fn permuted_index(old: usize, from: usize, to: usize) -> usize {
    if old == from {
        to
    } else if from < to && old > from && old <= to {
        old - 1
    } else if from > to && old >= to && old < from {
        old + 1
    } else {
        old
    }
}

// ─────────────────────────────────────────────────────────────────────────
// AnimState — the shared drag-animation brain state (container-owned).
// ─────────────────────────────────────────────────────────────────────────

/// Shared drag-animation state. Each [`ReorderRowSlot`] registers its offset
/// `Animated<f32>` here (keyed by its stable `K`) at build time; the container's
/// erased drop-target channel drives them from the live cursor.
struct AnimState<K> {
    /// A DEDICATED, container-lifetime [`SignalScope`] that every per-row offset
    /// `Animated<f32>` is minted inside (see the builder). This is load-bearing:
    /// `animated()` calls `Signal::new`, which binds to the *current* reactive
    /// scope. Minted directly in the `for_each` view closure the signal would
    /// bind to the TRANSIENT per-item scope and be DISPOSED when that row is
    /// removed by a rebuild — yet the animation registry ticks the `Animated`
    /// (and the brain drives it) from OUTSIDE that scope, so a read after the
    /// removal would hit the torn-down cell and panic (the documented
    /// `for_each`/`dynamic` per-item-scope footgun; witnessed by
    /// `external_list_mutation_mid_drag_does_not_panic`). Minting inside THIS
    /// scope instead keeps the offset signals alive across row removals; the
    /// whole scope is disposed once, when the brain (and thus the column) drops.
    anim_scope: Rc<SignalScope>,
    /// Per-row offset animators, keyed by the row's stable identity. Populated
    /// by the slot at build (inside `anim_scope`), pruned on the slot's `Drop`.
    /// Persists across a reorder (keyed `for_each` reuses the slot).
    slots: HashMap<K, Rc<Animated<f32>>>,
    /// The cascade's motion scale, stamped by the column on
    /// the layout pass; every slide reads its `ExpandCollapse` role.
    motion: openapp_style::MotionScale,
    /// The last offset TARGET applied per key — the change-guard that keeps a
    /// per-Over `animate_to` from re-seeding the ease baseline every frame (the
    /// picked row is exempt: it `snap_to`s and stores its live target here too).
    targets: HashMap<K, f32>,
    /// The column-local `y` of the press, captured by the drag-source snapshot.
    /// The picked row's follow offset is `cursor_y − press_y` (grab point stays
    /// under the cursor).
    press_y: f32,
    /// The stable IDENTITY of the row picked up at press time, captured by the
    /// drag-source snapshot alongside `press_y`. The `DragSource` payload is a
    /// press-time ROW INDEX (`usize`), which an external `Signal<Vec<T>>`
    /// mutation mid-drag silently invalidates; the drop arms re-resolve THIS key
    /// against the live order (validate-at-drop) so a since-shifted row still
    /// lands at a valid slot and a since-removed dragged row is a clean no-op.
    /// Mirrors the Tree contains-gate template (commit 854e4014f), adapted to an
    /// index payload: identity, not the stale index, is the source of truth at
    /// drop. `None` before the first press.
    pressed_key: Option<K>,
}

impl<K> AnimState<K>
where
    K: Eq + Hash + Clone + Send + 'static,
{
    fn new() -> Self {
        Self {
            // Created eagerly at column construction (runtime is live); disposed
            // when the brain drops. Independent of any `for_each` per-item scope.
            anim_scope: Rc::new(SignalScope::new()),
            slots: HashMap::new(),
            motion: openapp_style::MotionScale::baseline(),
            targets: HashMap::new(),
            press_y: 0.0,
            pressed_key: None,
        }
    }

    /// Drive one `DragEvent::Over`: the picked row tracks the cursor 1:1
    /// (`snap_to`, clamped to list bounds) and every neighbor eases to
    /// `±row_height` to open the insertion gap at the hover index.
    fn drive_over(&mut self, from: usize, cursor_y: f32, rh: f32, order: &[K]) {
        let n = order.len();
        if n == 0 {
            return;
        }
        let from = from.min(n - 1);
        let hover = row_geometry(rh)
            .position_clamped(openapp_geo::space::Point::new(0.0, cursor_y), n)
            .unwrap_or(0);

        // Picked row: 1:1 follow (grab point under the cursor), clamped so its
        // top never leaves `[0, (n-1)·rh]`.
        let follow = cursor_y - self.press_y;
        let rows = FixedRows::new(rh);
        let picked_top = (rows.extent(from) + follow).clamp(0.0, rows.extent(n - 1));
        let picked_off = picked_top - rows.extent(from);
        if let Some(a) = self.slots.get(&order[from]) {
            a.snap_to(picked_off);
        }
        self.targets.insert(order[from].clone(), picked_off);

        // Neighbors: slide ±one row to open the gap. Guarded on target-change so
        // a steady cursor does not re-seed the EaseOut baseline every frame.
        for (i, key) in order.iter().enumerate() {
            if i == from {
                continue;
            }
            let target = if from < hover && i > from && i <= hover {
                -rh
            } else if from > hover && i >= hover && i < from {
                rh
            } else {
                0.0
            };
            let changed = self
                .targets
                .get(key)
                .is_none_or(|t| (*t - target).abs() > f32::EPSILON);
            if changed {
                if let Some(a) = self.slots.get(key) {
                    a.animate_to_with(target, self.slide());
                }
                self.targets.insert(key.clone(), target);
            }
        }
    }

    /// Collapse every non-resting offset back to `0` (EaseOut) — the terminal
    /// for cancel / release-outside / a stray cursor leaving the column.
    fn collapse(&mut self) {
        let to_reset: Vec<K> = self
            .targets
            .iter()
            .filter(|(_, t)| **t != 0.0)
            .map(|(k, _)| k.clone())
            .collect();
        for key in &to_reset {
            if let Some(a) = self.slots.get(key) {
                a.animate_to_with(0.0, self.slide());
            }
        }
        self.targets.clear();
    }

    /// A slide's timing: the `ExpandCollapse` motion role.
    fn slide(&self) -> (std::time::Duration, openapp_style::MotionEasing) {
        openapp_style::defaults::motion(
            &self.motion,
            openapp_style::defaults::MotionRole::ExpandCollapse,
        )
    }

    /// Settle after a `remove(from) + insert(to)` reorder: rebase every slot so
    /// its VISUAL position is continuous across the permutation, then ease it to
    /// its final slot. `residual = old_index·rh + current − new_index·rh`;
    /// neighbors already sit at their post-permutation position (residual ≈ 0),
    /// only the picked row eases in from the release position. Call with the
    /// key order captured BEFORE the reorder mutation.
    fn settle(&mut self, from: usize, to: usize, rh: f32, order_before: &[K]) {
        let rows = FixedRows::new(rh);
        for (old_idx, key) in order_before.iter().enumerate() {
            let new_idx = permuted_index(old_idx, from, to);
            let cur = self.slots.get(key).map_or(0.0, |a| a.value_signal().peek());
            let residual = rows.extent(old_idx) + cur - rows.extent(new_idx);
            if let Some(a) = self.slots.get(key) {
                a.snap_to(residual);
                a.animate_to_with(0.0, self.slide());
            }
        }
        self.targets.clear();
    }
}

// ─────────────────────────────────────────────────────────────────────────
// ReorderRowSlot — the internal per-row transform + elevation carrier.
// ─────────────────────────────────────────────────────────────────────────

/// One row's internal wrapper: a fixed-height flex item that MOVES its whole
/// subtree (the caller's row + its lift shadow) via a paint [`Affine`]
/// translate read from its shared `Animated<f32>` offset, and paints ABOVE its
/// neighbors while picked via [`Widget::paint_elevation`]. Built by
/// [`reorderable_column`]'s composed `for_each`; never constructed directly.
#[must_use = "Dropping this row owner retires its animation slot; retain it for the row lifetime"]
struct ReorderRowSlot<K: Eq + Hash + Clone + Send + 'static> {
    /// The row's stable identity (matches the shared `AnimState` map key + the
    /// container's `picked` signal).
    key: K,
    /// This row's offset animator — the SAME `Rc` registered in
    /// [`AnimState::slots`], so the container brain drives what this slot reads.
    anim: Rc<Animated<f32>>,
    /// The container's picked-row signal; this slot lifts (`paint_elevation` 1)
    /// exactly when `picked == Some(self.key)`.
    picked: Signal<Option<K>>,
    /// Shared brain state — held only so the slot can DE-register its offset on
    /// `Drop` (a genuinely-removed key, never a reorder permutation).
    anim_state: Rc<RefCell<AnimState<K>>>,
    /// The lift shadow as last PAINTED — the `elevation.drag` token of the
    /// painting theme. The theme-less damage hooks read it, so
    /// the halo they report is the halo that was drawn.
    lift: Cell<Shadow>,
    /// The column's `lift_style` part, painted over the picked row.
    lift_part: openapp_widget::SurfaceChrome,
    /// Child ownership and mounted references in declaration order.
    child: ChildSlot,

    /// The `flex 0/0` sizing that keeps this slot a uniform column flex item;
    /// its height is the column's [`RowPitch`] (so the `y / row_height`
    /// bucketing stays exact).
    sizing: LayoutStyle,
    pitch: RowPitch,
}

impl<K> ReorderRowSlot<K>
where
    K: Eq + Hash + Clone + Send + 'static,
{
    fn new(
        key: K,
        anim: Rc<Animated<f32>>,
        picked: Signal<Option<K>>,
        anim_state: Rc<RefCell<AnimState<K>>>,
        inner: impl Widget + 'static,
        pitch: RowPitch,
        lift_part: openapp_widget::SurfaceStyle,
    ) -> Self {
        Self {
            key,
            anim,
            picked,
            anim_state,
            lift: Cell::new(openapp_style::ElevationScale::baseline().drag),
            lift_part: openapp_widget::SurfaceChrome::new(lift_part),
            child: ChildSlot::deferred(inner.into_boxed_widget()),

            sizing: LayoutStyle::default(),
            pitch,
        }
        // Opt out of flex grow/shrink so no free-space distribution can drift a
        // row off its `index·row_height` band (the height is the pitch's).
        .flex_grow(0.0)
        .flex_shrink(0.0)
    }
}

impl<K> Renderable for ReorderRowSlot<K>
where
    K: Eq + Hash + Clone + Send + 'static,
{
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Read the offset via `.get()` (NOT `.peek()`) so this slot's `paint()`
        // registers a PaintOnly subscription on the animator's signal — that is
        // what re-paints the slot on every animation tick and re-consults
        // `transform()` for the moved ink. The visible move itself is applied
        // by `transform()`.
        let _ = self.anim.value_signal().get();
        // The one own ink: the PICKED row's lift — the `lift_style` part over
        // its stock box (the `elevation.drag` token; w5-65), cast under the row
        // (a parent paints before its child) and moved with it by the same
        // transform. `.get()` so a pick / drop repaints the slot.
        if self.picked.get().as_ref() == Some(&self.key) {
            let stock = crate::surface_fallback::reorder_lift_default(ctx.app_theme());
            // The readback is the shadow this paint casts, resolved exactly as
            // the part paints it.
            self.lift.set(self.lift_part.style.resolve_shadow(
                stock.shadow.unwrap_or(openapp_style::ShadowStyle::NONE),
                ctx.app_theme(),
            ));
            self.lift_part.paint(ctx, bounds, stock);
        }
    }
}

impl<K> Widget for ReorderRowSlot<K>
where
    K: Eq + Hash + Clone + Send + 'static,
{
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ReorderRowSlot"
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.child.id() {
            out.push(id);
        }
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.child.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.child.forget(id);
    }

    /// A single-child FILL (padding 0, child at its own fixed height, `TopLeft`)
    /// — the `Container` idiom, so the caller's row lays out inside this slot.
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(
            TaffyStyleContribution::fill()
                // sizing-ssot-22: classified ANCHORED (`Some(TopLeft)`), not
                // fill(`None`) — the flip was empirically INERT in the
                // representative 3-row scene (card -22 dump evidence
                // `s22_reorderable_column_{before,after}.png`, byte-identical:
                // the slot box equals the fixed-height row wrapper's box, so
                // there is no free space for a stretch regime to distribute),
                // and the slot's fixed `index·row_height` band contract (drag
                // chrome) must never be perturbed by one. Revisit only with a
                // scene that needs slot-filling rows.
                // w5-105b (ruling a): the LOGICAL top start — the top-left in a
                // left-to-right window, the top-right in a right-to-left one.
                // Under Ltr byte-identical.
                .with_anchor(Alignment::StartTop), // sizing-ssot-01 (S1): a DELIBERATE fill container, not a transparent
                                                   // reactive wrapper - grows unconditionally.
        )
    }

    /// Route the sizing carrier (fixed height + `flex 0/0`) through the existing
    /// `layout_style` hook (no new runtime-dispatched method — the `Sizable`
    /// contract).
    fn layout_style(&self) -> LayoutStyle {
        let mut style = Sizable::into_layout_style(self);
        RowPitch::pin(&mut style, self.pitch.get());
        style
    }

    /// The slot's band is the column's pitch at its cascade.
    fn layout_style_resolved(&self, cascade: &openapp_style::ComputedStyle) -> LayoutStyle {
        let mut style = Sizable::into_layout_style(self).resolve_spacing(&cascade.spacing);
        RowPitch::pin(&mut style, self.pitch.resolve(cascade));
        style
    }

    /// The animated per-row vertical offset — the whole reorder motion. Read via
    /// `.peek()` here (the repaint subscription is held by `paint()` above);
    /// identity at rest (`offset == 0`) takes the byte-exact no-transform paint
    /// path. A non-zero offset composes for BOTH paint and hit-test.
    fn mapping(&self) -> openapp_widget::Mapping {
        openapp_widget::Mapping::new().transform(
            openapp_widget::MappingValue::<f32>::from(self.anim.value_signal())
                .map(|y| Affine::translate(0.0, y)),
        )
    }

    /// The lift's reach, ARMED: a slot's shadow may appear (a pick) or must be
    /// erased (a drop) on any frame it is dirty, so the halo of the last
    /// painted `elevation.drag` is reported whether or not the row is picked
    /// now — the focus ring's armed-reach rule.
    fn paint_overflow(&self) -> Insets {
        // w5-65 — plus the `lift_style` part's declared shadow / border reach
        // (theme-free: its stock shadow reads the baseline `elevation.drag`).
        let declared = if self.lift_part.is_explicit() {
            self.lift_part
                .overflow(openapp_style::ElevationScale::baseline().drag)
        } else {
            Insets::ZERO
        };
        openapp_widget::union_overflow(openapp_widget::shadow_overflow(self.lift.get()), declared)
    }

    /// The ink outside the slot RIGHT NOW: the lift halo only while picked.
    fn ink_overflow(&self) -> Insets {
        if self.picked.peek().as_ref() == Some(&self.key) {
            openapp_widget::union_overflow(
                openapp_widget::shadow_overflow(self.lift.get()),
                crate::surface_fallback::declared_part_ink(&self.lift_part),
            )
        } else {
            Insets::ZERO
        }
    }

    /// Raise the PICKED row above its neighbors in paint order (composites on
    /// top of the rows it crosses). Paint-order only — layout / hit-test / damage
    /// keep this row in its natural slot.
    fn paint_elevation(&self) -> i32 {
        if self.picked.peek().as_ref() == Some(&self.key) {
            1
        } else {
            0
        }
    }
}

impl<K> Sizable for ReorderRowSlot<K>
where
    K: Eq + Hash + Clone + Send + 'static,
{
    fn sizing(&self) -> &LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut LayoutStyle {
        &mut self.sizing
    }
}

impl<K> Drop for ReorderRowSlot<K>
where
    K: Eq + Hash + Clone + Send + 'static,
{
    fn drop(&mut self) {
        // A genuinely-removed key (NOT a reorder — that reuses the slot): release
        // its offset animator + change-guard entry so the `Animated` (and its
        // runtime animation-registry handle) drop. `try_borrow_mut` because the
        // brain may already be borrowed on an unusual teardown path.
        if let Ok(mut st) = self.anim_state.try_borrow_mut() {
            st.slots.remove(&self.key);
            st.targets.remove(&self.key);
        }
    }
}

/// **The column's ONE row pitch**: an explicit
/// [`ReorderableColumn::row_height`], else the Body row type × the density.
/// Every row band resolves it at its covering cascade (the mounted layout
/// read) and keeps it, so the fixed-band drag bucketing reads the pitch the
/// rows were laid out at.
#[derive(Clone)]
struct RowPitch {
    explicit: Rc<Cell<Option<f32>>>,
    prepared: Rc<Cell<f32>>,
}

impl RowPitch {
    fn new() -> Self {
        Self {
            explicit: Rc::new(Cell::new(None)),
            prepared: Rc::new(Cell::new(openapp_style::defaults::row_pitch(
                openapp_style::TypeScale::baseline().body,
                &openapp_style::Density::regular(),
            ))),
        }
    }

    /// The pitch the last resolution kept (the cascade-less drag paths).
    fn get(&self) -> f32 {
        self.prepared.get()
    }

    fn set_explicit(&self, height: f32) {
        self.explicit.set(Some(height));
        self.prepared.set(height);
    }

    /// Resolve the pitch under `cascade` and keep it.
    fn resolve(&self, cascade: &openapp_style::ComputedStyle) -> f32 {
        let pitch = self.explicit.get().unwrap_or_else(|| {
            crate::typography::row(
                cascade,
                cascade.type_scale.body,
                crate::typography::RowType::Declared(None),
            )
            .pitch
        });
        self.prepared.set(pitch);
        pitch
    }

    /// Pin `style` to one fixed band of `pitch` (height + min height), the
    /// `index·row_height` contract.
    fn pin(style: &mut LayoutStyle, pitch: f32) {
        style.height = Some(openapp_style::Dimension::Px(pitch));
        style.min_height = Some(openapp_style::Dimension::Px(pitch));
    }
}

/// The fixed-height row wrapper: the caller's row inside one
/// band of the column's [`RowPitch`], `flex 0/0` so no free-space
/// distribution drifts it off its `index·row_height` band — the `Container`
/// fill idiom with the height resolved at the cascade.
struct ReorderRowBand {
    child: ChildSlot,
    pitch: RowPitch,
    sizing: LayoutStyle,
}

impl ReorderRowBand {
    fn new(inner: impl Widget + 'static, pitch: RowPitch) -> Self {
        Self {
            child: ChildSlot::deferred(inner.into_boxed_widget()),
            pitch,
            sizing: LayoutStyle::default(),
        }
        .flex_grow(0.0)
        .flex_shrink(0.0)
    }
}

impl Renderable for ReorderRowBand {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for ReorderRowBand {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ReorderRowBand"
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.child.id() {
            out.push(id);
        }
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.child.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.child.forget(id);
    }

    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::fill())
    }

    fn layout_style(&self) -> LayoutStyle {
        let mut style = Sizable::into_layout_style(self);
        RowPitch::pin(&mut style, self.pitch.get());
        style
    }

    fn layout_style_resolved(&self, cascade: &openapp_style::ComputedStyle) -> LayoutStyle {
        let mut style = Sizable::into_layout_style(self).resolve_spacing(&cascade.spacing);
        RowPitch::pin(&mut style, self.pitch.resolve(cascade));
        style
    }
}

impl Sizable for ReorderRowBand {
    fn sizing(&self) -> &LayoutStyle {
        &self.sizing
    }
    fn sizing_mut(&mut self) -> &mut LayoutStyle {
        &mut self.sizing
    }
}

// ─────────────────────────────────────────────────────────────────────────
// ReorderableColumn — the public composed container.
// ─────────────────────────────────────────────────────────────────────────

/// A drop-target acceptance probe: `(dragged payload, pointer) → accept?`.
type CanAccept = Rc<dyn Fn(&usize, Point) -> bool>;
/// A drag-enter notification for the drop target's hover affordance.
type DragEnter = Rc<dyn Fn(&usize)>;

/// A drag-to-reorder vertical list built over a `Signal<Vec<T>>`.
///
/// Construct via [`reorderable_column`]; the type is generic over the row KEY
/// `K` only (mirroring [`openapp_widget::ForEach`]) — the item type `T` and the
/// per-item widget `W` are erased into the composed `for_each` child + the
/// signal-facing closures.
pub struct ReorderableColumn<K: Eq + Hash + Clone + 'static> {
    /// Child ownership and mounted references in declaration order.
    child: ChildSlot,
    bounds: openapp_widget::GeometryBounds,

    /// This node's own canonical id (written by the arena via `widget_id_sink`).
    repaint: Rc<RefCell<Option<openapp_widget::RepaintHandle>>>,
    /// The shared per-row pitch. Shared so `.row_height(..)`
    /// updates it before mount and the already-composed `for_each` row wrapper
    /// + the drag/drop closures all observe the final value.
    row_height: RowPitch,
    /// Reads the CURRENT item count off the backing signal (erases `T`).
    len: Rc<dyn Fn() -> usize>,
    /// Projects the CURRENT `Vec<T>` order to its keys (erases `T`) — the
    /// index↔key map the animation brain needs to address slots by index.
    order: Rc<dyn Fn() -> Vec<K>>,
    /// Applies the reorder `remove(from) + insert(to)` to the backing signal.
    /// THIS is the root-cause mutation the reorder tests pin.
    reorder: Rc<dyn Fn(usize, usize)>,
    /// The shared drag-animation brain (slot offset registry + change-guard +
    /// press anchor). Driven by the erased drop-target channel.
    anim_state: Rc<RefCell<AnimState<K>>>,
    /// The picked-row signal (reactive): drives each row's lift shadow +
    /// `paint_elevation`. `None` when no drag is in flight.
    picked: Signal<Option<K>>,
    /// The `lift_style` part, shared with the composed row closure so
    /// a builder call after construction reaches every row built later (the
    /// `row_height` discipline).
    lift_part: Rc<RefCell<openapp_widget::SurfaceStyle>>,
    /// `.animated(bool)` gate (default `true`). `false` builds a plain row
    /// wrapper and every drag-anim hook early-returns.
    animated_enabled: Rc<Cell<bool>>,
    /// **The single [`LayoutStyle`] carrier for the COLUMN
    /// itself.** Margin + the six width/height/min/max size overrides, read at
    /// the [`Widget::layout_style`] delegate via `Sizable::into_layout_style`.
    /// Default ([`LayoutStyle::default`]) contributes nothing, so an un-sized
    /// `reorderable_column(..)` lays out byte-identically. Orthogonal to the
    /// per-ROW [`ReorderRowSlot`] sizing + to
    /// [`Self::taffy_style_contribution`] (which shapes the CHILD flex stack).
    sizing: LayoutStyle,
    _key: PhantomData<K>,
}

impl<K> ReorderableColumn<K>
where
    K: Eq + Hash + Clone + Send + 'static,
{
    /// Fix the per-row height (logical px). The explicit height wins; the
    /// density sets the default (the Body row type × the theme's
    /// [`openapp_style::Density`]). Clamped to a sane minimum
    /// (`MIN_ROW_HEIGHT`); non-finite inputs use that minimum. Call BEFORE
    /// mounting.
    pub fn row_height(self, row_height: f32) -> Self {
        self.row_height
            .set_explicit(FixedRows::new(row_height).pitch().max(MIN_ROW_HEIGHT));
        self
    }

    /// Enable (default) or disable the drag ANIMATION. When `false` the widget
    /// reorders on drop with NO drag-time visual feedback (an instant snap) and
    /// builds no per-row transform slot — a strict behavioral no-op for headless
    /// tests / callers that want the instant reorder. Call BEFORE mounting.
    pub fn animated(self, on: bool) -> Self {
        self.animated_enabled.set(on);
        self
    }

    /// **Style the PICKED row's lift** (the surface under the row
    /// being dragged). A [`openapp_widget::SurfaceStyle`] part: `shadow`
    /// replaces the lift, `background` / `corner_radius` / `border` give the
    /// lifted row a surface. Stock look: the `elevation.drag` token of the
    /// painting theme, no fill. Every field is reactive (a `Signal` repaints).
    pub fn lift_style(self, style: openapp_widget::SurfaceStyle) -> Self {
        *self.lift_part.borrow_mut() = style;
        self
    }
}

impl<K> Renderable for ReorderableColumn<K>
where
    K: Eq + Hash + Clone + Send + 'static,
{
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // No own paint — the runtime paints the composed `for_each` child + rows
        // via the arena `children()` traversal.
    }
}

impl<K> Widget for ReorderableColumn<K>
where
    K: Eq + Hash + Clone + Send + 'static,
{
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ReorderableColumn"
    }

    /// Surface the COLUMN's own margin + size overrides
    /// from the [`LayoutStyle`] carrier. `LayoutStyle::default` contributes nothing, so
    /// an un-sized `reorderable_column(..)` is byte-identical; orthogonal to
    /// [`Self::taffy_style_contribution`], which shapes the CHILD flex stack.
    fn layout_style(&self) -> LayoutStyle {
        Sizable::into_layout_style(self)
    }

    /// Stamp the cascade's motion scale into the brain.
    fn layout_style_resolved(&self, cascade: &openapp_style::ComputedStyle) -> LayoutStyle {
        if let Ok(mut st) = self.anim_state.try_borrow_mut() {
            st.motion = cascade.motion;
        }
        self.layout_style().resolve_spacing(&cascade.spacing)
    }

    fn children(&self, out: &mut Vec<WidgetId>) {
        if let Some(id) = self.child.id() {
            out.push(id);
        }
    }

    /// A vertical flex container with NO gap + NO padding, `Start`-aligned /
    /// `Start`-justified — mirrors [`openapp_widget::ForEach`] so the composed
    /// child's rows stack top-to-bottom from local `y = 0`. Zero padding is
    /// load-bearing for the `y / row_height` bucketing.
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::flex(FlexDirection::Column).with_align(AlignItems::Start))
    }

    fn register_children(&mut self, arena: &mut WidgetArena) {
        self.child.realize(arena);
    }

    fn forget_child(&mut self, id: WidgetId) {
        self.child.forget(id);
    }

    /// **Register the `DragSource<usize>` snapshot on THIS container's id.**
    ///
    /// Resolves the pressed row from the widget-LOCAL press position AND captures
    /// the press `y` as the picked row's follow anchor (`cursor − press`).
    fn geometry(&self) -> Option<openapp_widget::GeometryMount> {
        Some(openapp_widget::GeometryMount::bounds(&self.bounds))
    }

    fn mount(&self, mount: &openapp_widget::MountCtx<'_>) {
        *self.repaint.borrow_mut() = Some(mount.repaint_handle());
        {
            let repaint = mount.repaint_handle();

            let row_height = self.row_height.clone();
            let len = Rc::clone(&self.len);
            let reorder = Rc::clone(&self.reorder);
            let order = Rc::clone(&self.order);
            let anim_state = Rc::clone(&self.anim_state);
            let picked = self.picked.clone();
            let enabled = Rc::clone(&self.animated_enabled);

            // on_drop: resolve the destination ROW, reorder the signal (v0.1), then
            // ease the moved row into its final slot (settle rebase).
            let on_drop: Rc<dyn Fn(usize, Point)> = {
                let repaint = repaint.clone();
                let row_height = row_height.clone();
                let len = Rc::clone(&len);
                let reorder = Rc::clone(&reorder);
                let order = Rc::clone(&order);
                let anim_state = Rc::clone(&anim_state);
                let enabled = Rc::clone(&enabled);
                let picked = picked.clone();
                Rc::new(move |from: usize, pos: Point| {
                    let n = len();
                    if n == 0 {
                        picked.set(None);
                        // Drop end — clear the press-time identity so the NEXT drop
                        // through this container resolves against ITS payload, not
                        // this drag's stale `pressed_key` (see the final clear below).
                        anim_state.borrow_mut().pressed_key = None;
                        return;
                    }
                    let rh = row_height.get();

                    // ── Validate-at-drop (mirrors the Tree contains-gate 854e4014f,
                    //    adapted to an INDEX payload). The delivered `from` is the
                    //    press-time index snapshot; an external `Signal<Vec<T>>`
                    //    mutation mid-drag can shift or remove the dragged row,
                    //    silently invalidating it. Re-resolve the dragged row by the
                    //    identity captured at press time (`pressed_key`) against the
                    //    LIVE order: a shifted row lands at its CURRENT index; a
                    //    since-removed dragged row (`position` → None) is a clean
                    //    no-op — no reorder, no reinsertion. Absent a captured
                    //    identity (a bare `dispatch_drag_event` seam call that never
                    //    went through the press snapshot) fall back to the payload
                    //    index so the standalone contract still moves a row.
                    let resolved_from = match anim_state.borrow().pressed_key.clone() {
                        Some(k) => order().iter().position(|o| *o == k),
                        None => Some(from),
                    };

                    let did_reorder = if let Some(from) = resolved_from {
                        let to = row_geometry(rh)
                            .position_clamped(openapp_geo::space::Point::new(0.0, pos.y), n)
                            .unwrap_or(0);
                        if from < n && to < n && from != to {
                            // Capture the key order BEFORE the mutation for the rebase.
                            let order_before = order();
                            reorder(from, to);
                            if enabled.get() {
                                anim_state.borrow_mut().settle(from, to, rh, &order_before);
                            }
                            repaint.paint();
                            true
                        } else {
                            false
                        }
                    } else {
                        // The DRAGGED row was removed externally mid-drag: its
                        // identity is gone from the model. Clean no-op — never
                        // reinsert it; just release the lift below.
                        false
                    };

                    if !did_reorder && enabled.get() {
                        // NO reorder (self-drop `from == to`, a clamped/degenerate
                        // drop, OR a since-removed dragged row). The runtime's
                        // MouseUp→Drop arm consults our erased `can_accept` at the
                        // drop position BEFORE invoking this handler (runtime.rs — the
                        // accept verdict), and that consult re-runs `drive_over`,
                        // RE-LIFTING the picked row AFTER the terminal `on_drag_leave`
                        // already collapsed it. With no settle on this branch to
                        // override, collapse again so the row eases back to rest
                        // instead of freezing at its follow offset. (The reorder
                        // branch's settle already neutralizes the same re-lift.)
                        anim_state.borrow_mut().collapse();
                        repaint.paint();
                    }
                    // Whether or not a reorder happened, the drag is over: drop the
                    // lift (a `from == to` / clamped self-drop / removed-row no-op
                    // still un-picks, releasing the elevation/overlay).
                    picked.set(None);
                    // Drop END — clear the press-time identity captured by
                    // `mount`. `pressed_key` is meaningful ONLY for
                    // the lifetime of THIS drag (the validate-at-drop re-resolution
                    // above already consumed it); leaving it resident would let a
                    // LATER bare drop-delivery seam call (one that never ran the
                    // press snapshot, so it relies on the payload-index fallback)
                    // resolve against this drag's STALE identity instead of its own
                    // payload. Cleared at the terminal so the container returns to a
                    // no-identity rest state. NOTE: this is the on_drop terminal —
                    // NOT `on_drag_leave`, which fires (same frame) JUST BEFORE
                    // on_drop on a real drop; clearing there would blind the
                    // validate-at-drop re-resolution above (the nw10 gate).
                    anim_state.borrow_mut().pressed_key = None;
                })
            };

            // can_accept: the LIVE per-Over channel. Drives the follow + gap, then
            // returns the verdict. `pos` is target-LOCAL (column-local).
            let can_accept: CanAccept = {
                let repaint = repaint.clone();
                let row_height = row_height.clone();
                let len = Rc::clone(&len);
                let order = Rc::clone(&order);
                let anim_state = Rc::clone(&anim_state);
                let enabled = Rc::clone(&enabled);
                Rc::new(move |from: &usize, pos: Point| {
                    let from = *from;
                    if enabled.get() {
                        let n = len();
                        if n > 0 {
                            let ord = order();
                            anim_state
                                .borrow_mut()
                                .drive_over(from, pos.y, row_height.get(), &ord);
                            repaint.paint();
                        }
                    }
                    true
                })
            };

            // on_drag_enter: pickup — mark the pressed row picked (lift shadow +
            // paint_elevation raise).
            let on_drag_enter: DragEnter = {
                let order = Rc::clone(&order);
                let enabled = Rc::clone(&enabled);
                let picked = picked.clone();
                Rc::new(move |from: &usize| {
                    if !enabled.get() {
                        return;
                    }
                    {
                        let from = *from;
                        let ord = order();
                        if from < ord.len() {
                            picked.set(Some(ord[from].clone()));
                        }
                    }
                })
            };

            // on_drag_leave: the terminal — collapse every offset to rest + un-pick.
            // Fires on Esc / cancel / release-outside / a stray cursor leaving the
            // column; on a REAL drop it fires (same frame) just before `on_drop`,
            // which overrides it with the settle.
            let on_drag_leave: Rc<dyn Fn()> = {
                let repaint = repaint.clone();
                let anim_state = Rc::clone(&anim_state);
                let enabled = Rc::clone(&enabled);
                let picked = picked.clone();
                Rc::new(move || {
                    if !enabled.get() {
                        return;
                    }
                    anim_state.borrow_mut().collapse();
                    picked.set(None);
                    repaint.paint();
                })
            };

            let bounds = self.bounds.clone();
            let declaration =
                openapp_widget::DropDecl::new(move |payload: usize, pos| on_drop(payload, pos))
                    .resolve(move |payload, pos| {
                        if !can_accept(payload, pos) {
                            return None;
                        }
                        let region = bounds.local_peek()?;
                        let geometry = row_geometry(row_height.get());
                        let index = geometry.position_clamped(
                            openapp_geo::space::Point::new(pos.x, pos.y),
                            len(),
                        )?;
                        let rect = geometry.rect_of(
                            index,
                            openapp_geo::space::Rect::new(
                                region.origin.x,
                                region.origin.y,
                                region.size.width,
                                region.size.height,
                            ),
                        );
                        let rect = openapp_geo::space::Rect::new(
                            rect.origin.x,
                            rect.origin.y,
                            rect.size.width,
                            rect.size.height,
                        );
                        Some(if index < *payload {
                            openapp_widget::DropPlacement::Before(rect)
                        } else {
                            openapp_widget::DropPlacement::After(rect)
                        })
                    });
            // The drag terminal must land in the dispatch that ends the hover
            // (see `__private::drop_hover_hooks`), so the column takes the
            // workspace hooks rather than the public `hovered` signal.
            // The payload is an index into THIS column, so a row of another
            // column is refused, not read as the row at the same index here.
            mount.drop_target(openapp_widget::__private::own_drags_only(
                openapp_widget::__private::drop_hover_hooks(
                    declaration,
                    on_drag_enter,
                    on_drag_leave,
                ),
            ));
        }
        {
            let row_height = self.row_height.clone();
            let len = Rc::clone(&self.len);
            let order = Rc::clone(&self.order);
            let anim_state = Rc::clone(&self.anim_state);
            mount.drag_source(
                openapp_widget::__private::declining_drag_source(move |press_pos_local: Point| {
                    // The row under the press; the space below the last one holds
                    // nothing to drag.
                    let idx = row_geometry(row_height.get())
                        .position_at(openapp_geo::space::Point::new(0.0, press_pos_local.y))
                        .filter(|&row| row < len())?;
                    // Capture BOTH the follow anchor AND the picked row's stable
                    // IDENTITY. The returned payload is the press-time index, but an
                    // external mutation mid-drag can shift or remove that row, so the
                    // drop arms re-resolve `pressed_key` against the live order
                    // (validate-at-drop) rather than trusting the stale index.
                    let pressed_key = order().get(idx).cloned();
                    let mut st = anim_state.borrow_mut();
                    st.press_y = press_pos_local.y;
                    st.pressed_key = pressed_key;
                    Some(idx)
                })
                .ghost(reorderable_drag_ghost)
                .composed(true),
            );
        }
    }
}

/// The two required [`Sizable`] accessors over the
/// COLUMN's single `sizing` field (the six size builders + the
/// `into_layout_style` read point are the trait DEFAULTS, inherited). Mirrors
/// [`crate::Column`]; distinct from the per-row `ReorderRowSlot` `Sizable`.
impl<K> Sizable for ReorderableColumn<K>
where
    K: Eq + Hash + Clone + Send + 'static,
{
    fn sizing(&self) -> &LayoutStyle {
        &self.sizing
    }

    fn sizing_mut(&mut self) -> &mut LayoutStyle {
        &mut self.sizing
    }
}

// ─────────────────────────────────────────────────────────────────────────
// ─────────────────────────────────────────────────────────────────────────

/// The picked row lifts and follows the cursor: it IS the
/// in-flight feedback, so the runtime paints no ghost over it. ONE factory supplied by the
/// [`openapp_widget::DragSourceDecl`] at mount.
fn reorderable_drag_ghost(_theme: &openapp_style::Theme) -> DragGhost {
    DragGhost::Own
}

/// Build a drag-to-reorder vertical list over a `Signal<Vec<T>>`.
///
/// A reactive drop-in for [`openapp_widget::for_each`] that adds an animated
/// drag-to-reorder: the same `(items, key, view)` shape, but each row is
/// draggable — the picked row lifts + tracks the cursor while its neighbors
/// slide to open a gap, and dropping it on another row's y-band reorders `items`
/// (`remove(from) + insert(to)`) with a settle glide.
///
/// - `items` — the backing `Signal<Vec<T>>`. The reorder mutates it via
///   [`openapp_signals::Signal::update`]; the row builder reads it via `.get()`.
/// - `key` — projects each item to a STABLE identity `K` (index-as-key destroys
///   + rebuilds on every reorder — pass a stable per-item key).
/// - `view` — builds one item's row content. It is wrapped internally to a fixed
///   `row_height` (default the Body row type × the density, override with
///   [`ReorderableColumn::row_height`]) inside a transform slot.
///
/// # Index semantics
///
/// `to` is the destination ROW index (NOT an off-by-one insertion slot). With
/// `[A, B, C]`: dragging `A` (from 0) onto row 2 → `move(0, 2)` → `[B, C, A]`.
/// A drop below the last row clamps to `len-1`; a self-drop (`from == to`) is a
/// no-op.
///
/// # Animation
///
/// Enabled by default; call [`ReorderableColumn::animated`]`(false)` to opt out
/// (an instant snap, no per-row transform slot).
///
/// ```no_run
/// use openapp_signals::Signal;
/// use openapp_widgets::{reorderable_column, container};
///
/// #[derive(Clone)]
/// struct Item {
///     id: u64,
/// }
///
/// let items = Signal::new(vec![Item { id: 1 }, Item { id: 2 }]);
/// let _list = reorderable_column(items, |it: &Item| it.id, |_it: &Item| container())
///     .row_height(32.0);
/// ```
pub fn reorderable_column<T, K, W>(
    items: impl Into<openapp_signals::SignalBinding<Vec<T>>>,
    key: impl Fn(&T) -> K + 'static,
    view: impl Fn(&T) -> W + 'static,
) -> ReorderableColumn<K>
where
    T: Clone + 'static,
    K: Eq + Hash + Clone + Send + 'static,
    W: Widget + 'static,
{
    let items = items.into();
    let row_height = RowPitch::new();
    let animated_enabled: Rc<Cell<bool>> = Rc::new(Cell::new(true));
    let lift_part: Rc<RefCell<openapp_widget::SurfaceStyle>> =
        Rc::new(RefCell::new(openapp_widget::SurfaceStyle::default()));
    let anim_state: Rc<RefCell<AnimState<K>>> = Rc::new(RefCell::new(AnimState::new()));
    let picked: Signal<Option<K>> = Signal::new(None);

    // Share the key projection between the `for_each` key arg, the `order`
    // closure, and the row builder (each needs `key(t)`).
    let key: Rc<dyn Fn(&T) -> K> = Rc::new(key);

    let len: Rc<dyn Fn() -> usize> = {
        let items = items.clone();
        Rc::new(move || items.peek().len())
    };
    let order: Rc<dyn Fn() -> Vec<K>> = {
        let key = Rc::clone(&key);
        let items = items.clone();
        Rc::new(move || items.peek().iter().map(|t| key(t)).collect())
    };
    let reorder: Rc<dyn Fn(usize, usize)> = {
        let items = items.clone();
        Rc::new(move |from: usize, to: usize| {
            // ROOT-CAUSE reorder (AP#18 revert-replay neutralizes this call).
            let mut next = items.peek();
            let before = if to > from { to + 1 } else { to };
            if crate::item_move::move_before(&mut next, from, before).is_some() {
                items.set(next);
            }
        })
    };

    // Compose `for_each` INTERNALLY. Each row's `view(t)` is wrapped to a fixed
    // height; when animation is ON it is further wrapped in a `ReorderRowSlot`
    // (transform + elevation) carrying its own offset animator + a reactive lift
    // shadow. When OFF the wrapper is the EXACT v0.1 fixed-height container (no
    // slot / no transform / no shadow) — a byte-for-byte v0.1 row.
    let child = {
        let key_for_key = Rc::clone(&key);
        let key_for_view = Rc::clone(&key);
        let row_height = row_height.clone();
        let anim_state = Rc::clone(&anim_state);
        let animated_enabled = Rc::clone(&animated_enabled);
        let lift_part = Rc::clone(&lift_part);
        let picked = picked.clone();
        for_each(
            move || items.get(),
            move |t: &T| key_for_key(t),
            move |t: &T| -> Box<dyn Widget> {
                // sizing-ssot-33 (S3): the two `container()` row wrappers below
                // ride the `-21` FillContainer regime, NOT the `-31` bare
                // `column()`/`row()` flip (a `container()` is untouched by the
                // column/row default flip). Their fixed `.height(h)` +
                // `flex_grow(0)`/`flex_shrink(0)` keep the fixed row-band drag
                // contract intact. Framedump-verified: the drag chrome / row
                // wrappers do not fight the fill (04_reorderable_rest.png,
                // session scratchpad/ssot33) — no `.align(TopLeft)` opt-out
                // needed; the ReorderableColumn's OWN slot emitter stays
                // anchored (see `taffy_style_contribution`).
                if animated_enabled.get() {
                    let kv = key_for_view(t);
                    let inner = ReorderRowBand::new(view(t), row_height.clone());
                    // Create the offset animator INSIDE the brain's dedicated
                    // `anim_scope` (NOT this `for_each` view closure's transient
                    // per-item scope) so `animated()`'s inner `Signal::new` binds
                    // to a container-lifetime scope and survives this row being
                    // removed by a later rebuild — the per-item-scope footgun the
                    // `external_list_mutation_mid_drag` witness pins. Clone the
                    // `Rc<SignalScope>` out of a short borrow so the `.run(..)`
                    // body's `slots.insert` re-borrow does not alias it.
                    let scope = Rc::clone(&anim_state.borrow().anim_scope);
                    let anim = Rc::new(scope.run(|| motion_animated(0.0)));
                    anim_state
                        .borrow_mut()
                        .slots
                        .insert(kv.clone(), Rc::clone(&anim));
                    Box::new(ReorderRowSlot::new(
                        kv,
                        anim,
                        picked.clone(),
                        Rc::clone(&anim_state),
                        inner,
                        row_height.clone(),
                        lift_part.borrow().clone(),
                    ))
                } else {
                    Box::new(ReorderRowBand::new(view(t), row_height.clone()))
                }
            },
        )
    };

    ReorderableColumn {
        child: ChildSlot::deferred(child.into_boxed_widget()),
        bounds: openapp_widget::GeometryBounds::default(),

        repaint: Rc::new(RefCell::new(None)),
        row_height,
        len,
        order,
        reorder,
        anim_state,
        picked,
        animated_enabled,
        lift_part,
        sizing: LayoutStyle::default(),
        _key: PhantomData,
    }
}

#[cfg(test)]
mod deferred_geometry_tests {
    use super::*;
    #[test]
    fn row_height_is_finite_for_every_invalid_builder_input() {
        openapp_widgets_testkit::on_main(|| {
            for height in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, -2.0, 0.0] {
                let column =
                    reorderable_column(Signal::new(vec![1u32, 2]), |v| *v, |_| crate::container())
                        .row_height(height);
                assert!(column.row_height.get().is_finite(), "height {height}");
                assert!(column.row_height.get() >= MIN_ROW_HEIGHT);
            }
        });
    }
    #[test]
    fn fixed_slot_picking_has_explicit_edges_and_outside_policy() {
        assert_eq!(
            row_geometry(24.0)
                .position_clamped(openapp_geo::space::Point::new(0.0, -10.0), 3)
                .unwrap_or(0),
            0
        );
        assert_eq!(
            row_geometry(24.0)
                .position_clamped(openapp_geo::space::Point::new(0.0, 23.999), 3)
                .unwrap_or(0),
            0
        );
        assert_eq!(
            row_geometry(24.0)
                .position_clamped(openapp_geo::space::Point::new(0.0, 24.0), 3)
                .unwrap_or(0),
            1
        );
        assert_eq!(
            row_geometry(24.0)
                .position_clamped(openapp_geo::space::Point::new(0.0, 72.0), 3)
                .unwrap_or(0),
            2
        );
        assert_eq!(
            row_geometry(24.0)
                .position_clamped(openapp_geo::space::Point::new(0.0, f32::INFINITY), 3)
                .unwrap_or(0),
            2
        );
        assert_eq!(
            row_geometry(24.0)
                .position_clamped(openapp_geo::space::Point::new(0.0, f32::NAN), 3)
                .unwrap_or(0),
            0
        );
        // An empty list has no row (the call sites read it as row 0).
        assert_eq!(
            row_geometry(24.0).position_clamped(openapp_geo::space::Point::new(0.0, 9.0), 0),
            None
        );
    }
}
