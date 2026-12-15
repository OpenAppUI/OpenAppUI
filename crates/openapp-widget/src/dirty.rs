//! [`DirtyBits`] — the three independent per-widget dirty bits.
//!
//! Each widget in a [`crate::WidgetArena`] carries a sidecar `DirtyBits`
//! entry (mirroring the `WidgetBounds` sidecar at
//! `crates/openapp-widget/src/hit_test.rs:56`). The three bits answer
//! three independent questions for the next-frame work scheduler:
//!
//! - [`DirtyBits::layout_dirty`] — does this widget need relayout
//!   (Taffy rebuild + parent intrinsic-size invalidation)?
//! - [`DirtyBits::paint_dirty`] — does this widget need repaint
//!   (re-run `widget.paint(...)` next frame)?
//! - [`DirtyBits::accessibility_dirty`] — does this widget need an
//!   accessibility-tree republish (role / state / name / value changed,
//!   or the widget was marked for relayout)?
//!
//! The three are *independent*. A `Style::color` write flips
//! `paint_dirty` only; a box-sizing write (a `LayoutStyle::width` edit via
//! `layout_style()`) flips all three (bounds may move, AT-tree must
//! update); a focus change flips
//! `paint_dirty + accessibility_dirty` but not `layout_dirty`. Treating
//! them as one bit (the naive `dirty: bool`) is the anti-shape this type
//! exists to prevent — it would relayout the world on every color
//! change.
//!
//! No bounds-delta threshold applies to the accessibility bit: every
//! layout mark sets it, and nothing retracts it before the end-of-frame
//! clear, so a widget's own layout change republishes its accessibility
//! node whether its bounds then move by a sub-pixel amount, by many
//! pixels, or not at all.
//!
//! # Storage shape — sidecar, not embedded
//!
//! [`crate::Widget`] is `&self`-disciplined (every trait method takes
//! `&self`). Per-widget mutable dirty bits would require `Cell<bool>`
//! plumbing inside every concrete `impl Widget` — 30+ widget types in
//! the workspace would each need bespoke fields. The sidecar shape
//! mirrors [`crate::test_support::WidgetBounds`] verbatim: the arena
//! owns `RefCell<HashMap<WidgetId, DirtyBits>>` and widgets stay clean
//! of bit-flip plumbing.
//!
//! The inner `Cell<bool>` (not `bool`) is load-bearing: the arena
//! hands out `&DirtyBits` borrows through
//! [`crate::WidgetArena::with_dirty_bits`], and the signal-write
//! propagation path needs to flip bits through that shared borrow.
//! `Cell<bool>` is the minimal safe-Rust primitive for interior
//! mutation through a shared reference.
//!
//! # Lifecycle
//!
//! - **Insert.** [`crate::WidgetArena::insert_dyn`] allocates a fresh
//!   `DirtyBits::new_dirty()` (all three bits `true`) per widget — every
//!   newly-inserted widget needs its first layout + paint +
//!   accessibility-tree publish.
//! - **Mark.** Signal-write propagation
//!   walks `widget_subscribers` and dispatches to [`Self::mark_paint`]
//!   ([`openapp_signals::FieldTag::PaintOnly`]) or [`Self::mark_layout`]
//!   ([`openapp_signals::FieldTag::LayoutAffecting`]). The
//!   `mark_layout` arm cascades all three bits + ancestor-walks for
//!   intrinsic-size invalidation.
//! - **Clear.** The runtime calls [`Self::clear`] at end-of-frame
//!   after paint completes; the next frame starts from the cleared state.
//! - **Remove.** [`crate::WidgetArena::remove`] does NOT drop the
//!   sidecar entry — the bits stay valid for one frame so the
//!   damage-rect computation can union `bounds_prev[wid]` with
//!   `Rect::ZERO` to erase the removed widget's pixels. The
//!   end-of-frame cleanup drops both maps in lockstep.

use std::cell::Cell;

/// Three independent dirty bits per widget — the storage primitive that
/// drives the next-frame work scheduler.
///
/// All three bits start `true` on construction via [`Self::new_dirty`]
/// — every freshly-inserted widget needs an initial layout + paint +
/// accessibility-tree publish on its first frame. Only the runtime flips
/// them (the signal-write propagation marks, the end-of-frame clear); a
/// widget asks for work by writing a signal its paint or layout reads.
///
/// # A public value is a snapshot
///
/// [`crate::WidgetArena::dirty_bits_for`] returns a by-value copy of a
/// widget's live bits, readable through [`Self::layout_dirty`] /
/// [`Self::paint_dirty`] / [`Self::accessibility_dirty`]. The copy has no
/// mutators: changing it could never reach the live entry.
#[derive(Debug, Clone)]
pub struct DirtyBits {
    /// Set when this widget needs relayout (size or position may
    /// change). The Taffy node-persistence pass consumes this bit
    /// to decide which subtrees to rebuild.
    layout_dirty: Cell<bool>,
    /// Canonical version of layout marks, including a repeated mark while dirty.
    /// A served root records this input; clearing dirt never rewinds its version.
    layout_revision: Cell<u64>,
    /// Set when this widget needs repaint (visual only; size
    /// unchanged). The damage-set construction consumes this bit
    /// alongside the per-window `bounds_prev` snapshot.
    paint_dirty: Cell<bool>,
    /// Set when this widget needs an accessibility-tree republish
    /// (role / state / name / value changed, or the widget was marked for
    /// relayout — with no bounds-delta threshold).
    accessibility_dirty: Cell<bool>,
}

impl DirtyBits {
    /// Construct a [`DirtyBits`] with all three bits set `true`.
    ///
    /// Called by [`crate::WidgetArena::insert_dyn`] (via
    /// `insert_inner`) every time a fresh widget enters the arena —
    /// the new widget needs its first layout pass + first paint pass
    /// + first accessibility-tree publish on the next frame.
    pub fn new_dirty() -> Self {
        Self {
            layout_dirty: Cell::new(true),
            layout_revision: Cell::new(1),
            paint_dirty: Cell::new(true),
            accessibility_dirty: Cell::new(true),
        }
    }

    /// Construct a [`DirtyBits`] with all three bits set `false`.
    ///
    /// Used internally by the end-of-frame clear path and by tests
    /// that want to seed a clean baseline. Production code typically
    /// uses [`Self::new_dirty`] (insert path) + [`Self::clear`]
    /// (end-of-frame).
    pub fn new_clean() -> Self {
        Self {
            layout_dirty: Cell::new(false),
            layout_revision: Cell::new(0),
            paint_dirty: Cell::new(false),
            accessibility_dirty: Cell::new(false),
        }
    }

    /// Set `paint_dirty` to `true`. Leaves `layout_dirty` and
    /// `accessibility_dirty` unchanged.
    ///
    /// Called by signal-write propagation when the affected widget's
    /// strongest FieldTag for the written signal is
    /// [`openapp_signals::FieldTag::PaintOnly`] — `Style::color`,
    /// `Style::background`, `Style::opacity`, `Style::shadow`,
    /// `Style::corner_radius` writes flow through this arm.
    pub(crate) fn mark_paint(&self) {
        self.paint_dirty.set(true);
    }

    /// Set all three bits to `true` — the [`openapp_signals::FieldTag::LayoutAffecting`]
    /// cascade.
    ///
    /// Called by signal-write propagation when the affected widget's
    /// strongest FieldTag for the written signal is
    /// [`openapp_signals::FieldTag::LayoutAffecting`] — box-sizing
    /// (`LayoutStyle::width` / `height` / `min` / `max` / `margin` via
    /// `layout_style()`) plus `Style::padding` / `Style::font_size`
    /// writes flow through this arm. A LayoutAffecting write sets `layout_dirty +
    /// paint_dirty + accessibility_dirty` on the widget (bounds may
    /// move, AT-tree must update). The ancestor-walk for intrinsic-
    /// size invalidation runs at the propagation site (NOT here — this
    /// method is the per-widget bit-flip, not the cascade).
    ///
    /// **No bounds-delta threshold.** The propagation site also enters the
    /// widget into its window's accessibility publish set, so a
    /// LayoutAffecting write republishes the widget's node however far its
    /// committed bounds then move — a sub-pixel nudge and an unchanged rect
    /// included.
    pub(crate) fn mark_layout(&self) {
        self.layout_revision
            .set(self.layout_revision.get().wrapping_add(1));
        self.layout_dirty.set(true);
        self.paint_dirty.set(true);
        self.accessibility_dirty.set(true);
    }

    /// Set `layout_dirty` + `accessibility_dirty` to `true`, but leave
    /// `paint_dirty` UNCHANGED — the ANCESTOR-only variant of
    /// [`Self::mark_layout`].
    ///
    /// **Why this exists (paint-cascade decouple).** On a
    /// [`openapp_signals::FieldTag::LayoutAffecting`] write, the dirtied
    /// LEAF gets the full [`Self::mark_layout`] (its own pixels change,
    /// so it must repaint), but the ANCESTOR-walk
    /// ([`crate::Runtime::ancestor_walk_for_layout`]) needs ancestors only
    /// to RE-LAYOUT — it must NOT pre-emptively mark them `paint_dirty`.
    /// An ancestor only needs to repaint if its (or a descendant's)
    /// COMMITTED BOUNDS actually move; that is decided AFTER the layout
    /// solve by the per-pass bounds-commit walk
    /// (`runtime.rs` Move-B), which re-marks `paint_dirty` on exactly the
    /// nodes whose committed rect changed (`commit_cache_hit == false`).
    ///
    /// The pre-fix `mark_layout` cascade flipped `paint_dirty` on EVERY
    /// intrinsic-sized ancestor up to the window-sized root, so a content
    /// edit that changed NO measured size still contributed the root's
    /// ~full-window rect to the `DamageSet` → the 80%
    /// `FULL_REPAINT_THRESHOLD` tripped → partial repaint never engaged.
    /// Decoupling paint from the ancestor layout cascade keeps the damage
    /// localized to the leaf when nothing reflows, while the commit-walk
    /// paint-on-bounds-change correctly repaints any ancestor / sibling
    /// that DID move (no stale ghost).
    ///
    /// `accessibility_dirty` is still set on ancestors (a relayout can
    /// shift an ancestor's bounds); as for [`Self::mark_layout`], no
    /// bounds-delta threshold retracts it.
    pub(crate) fn mark_layout_only(&self) {
        self.layout_revision
            .set(self.layout_revision.get().wrapping_add(1));
        self.layout_dirty.set(true);
        self.accessibility_dirty.set(true);
    }

    /// Set `accessibility_dirty` to `true`. Leaves `layout_dirty` and
    /// `paint_dirty` unchanged.
    ///
    /// Called when a widget's accessibility-relevant state changes
    /// independent of its visual / layout state — e.g., an
    /// `aria-label` change (`Style::name` is `PaintOnly` from a paint
    /// standpoint but still requires AT republish).
    pub(crate) fn mark_accessibility(&self) {
        self.accessibility_dirty.set(true);
    }

    /// Clear all three bits to `false`.
    ///
    /// Called by the runtime at end-of-frame after paint completes.
    /// The next-frame work scheduler sees clean bits until a signal
    /// write or the runtime's own propagation flips them.
    pub(crate) fn clear(&self) {
        self.layout_dirty.set(false);
        self.paint_dirty.set(false);
        self.accessibility_dirty.set(false);
    }

    /// Read by the root solver's served-input key; not a second dirty producer.
    pub(crate) fn layout_revision(&self) -> u64 {
        self.layout_revision.get()
    }

    /// Returns the current `layout_dirty` bit value.
    pub fn layout_dirty(&self) -> bool {
        self.layout_dirty.get()
    }

    /// Returns the current `paint_dirty` bit value.
    pub fn paint_dirty(&self) -> bool {
        self.paint_dirty.get()
    }

    /// Returns the current `accessibility_dirty` bit value.
    pub fn accessibility_dirty(&self) -> bool {
        self.accessibility_dirty.get()
    }
}

impl Default for DirtyBits {
    /// Defaults to all-dirty per [`Self::new_dirty`] — the insert-time
    /// state. Test code that wants a clean baseline uses
    /// [`Self::new_clean`] explicitly.
    fn default() -> Self {
        Self::new_dirty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// [`DirtyBits::new_dirty`] starts with all three bits set
    /// `true` — the insert-path baseline.
    #[test]
    fn layout_revision_counts_repeated_marks_and_ignores_non_layout_operations() {
        let bits = DirtyBits::new_clean();
        let initial = bits.layout_revision();
        bits.mark_layout();
        bits.mark_layout();
        bits.mark_layout_only();
        assert_eq!(bits.layout_revision(), initial + 3);
        assert!(bits.layout_dirty() && bits.paint_dirty() && bits.accessibility_dirty());
        let served = bits.layout_revision();
        bits.clear();
        bits.mark_paint();
        bits.mark_accessibility();
        bits.clear();
        assert_eq!(
            bits.layout_revision(),
            served,
            "paint, AX and consumption are not layout inputs"
        );
        assert!(!bits.layout_dirty());
        bits.mark_layout_only();
        assert_eq!(bits.layout_revision(), served + 1);
    }

    #[test]
    fn cloned_dirty_revision_is_an_independent_snapshot() {
        let original = DirtyBits::new_dirty();
        let copy = original.clone();
        let version = original.layout_revision();
        copy.mark_layout();
        copy.clear();
        assert_eq!(original.layout_revision(), version);
        assert_eq!(copy.layout_revision(), version + 1);
        assert!(original.layout_dirty());
        assert!(!copy.layout_dirty());
    }

    #[test]
    fn new_dirty_starts_all_true() {
        let d = DirtyBits::new_dirty();
        assert!(d.layout_dirty());
        assert!(d.paint_dirty());
        assert!(d.accessibility_dirty());
    }

    /// [`DirtyBits::new_clean`] starts with all three bits set
    /// `false` — the post-end-of-frame baseline.
    #[test]
    fn new_clean_starts_all_false() {
        let d = DirtyBits::new_clean();
        assert!(!d.layout_dirty());
        assert!(!d.paint_dirty());
        assert!(!d.accessibility_dirty());
    }

    /// [`DirtyBits::clear`] sets all three bits to `false`.
    #[test]
    fn clear_sets_all_three_false() {
        let d = DirtyBits::new_dirty();
        d.clear();
        assert!(!d.layout_dirty());
        assert!(!d.paint_dirty());
        assert!(!d.accessibility_dirty());
    }

    /// [`DirtyBits::mark_paint`] flips ONLY `paint_dirty` — the three
    /// bits are independent.
    #[test]
    fn mark_paint_flips_only_paint() {
        let d = DirtyBits::new_clean();
        d.mark_paint();
        assert!(!d.layout_dirty(), "layout_dirty must stay false");
        assert!(d.paint_dirty(), "paint_dirty must be true after mark_paint");
        assert!(
            !d.accessibility_dirty(),
            "accessibility_dirty must stay false"
        );
    }

    /// [`DirtyBits::mark_layout`] flips ALL THREE bits — the
    /// LayoutAffecting cascade.
    #[test]
    fn mark_layout_flips_all_three() {
        let d = DirtyBits::new_clean();
        d.mark_layout();
        assert!(d.layout_dirty());
        assert!(d.paint_dirty());
        assert!(d.accessibility_dirty());
    }

    /// [`DirtyBits::mark_accessibility`] flips ONLY
    /// `accessibility_dirty` — independent of layout + paint.
    #[test]
    fn mark_accessibility_flips_only_a11y() {
        let d = DirtyBits::new_clean();
        d.mark_accessibility();
        assert!(!d.layout_dirty());
        assert!(!d.paint_dirty());
        assert!(d.accessibility_dirty());
    }

    /// `Clone` produces an independent struct — mutating the clone
    /// does NOT affect the original. The snapshot accessor
    /// [`crate::WidgetArena::dirty_bits_for`] returns a clone, and
    /// callers expect the clone to be detached from the live cell.
    #[test]
    fn clone_is_independent() {
        let original = DirtyBits::new_clean();
        let clone = original.clone();
        clone.mark_paint();
        assert!(clone.paint_dirty());
        assert!(
            !original.paint_dirty(),
            "mutating clone must not affect the original"
        );
    }
}
