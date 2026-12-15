//! [`FieldTag`] — the dirty-bit classifier for signal-driven fields.
//!
//! A `FieldTag` answers one question about a `(WidgetId, SignalKey)`
//! edge: when this signal writes, which subset of the three per-subtree
//! dirty bits should the runtime flip on the subscribing widget?
//!
//! - [`FieldTag::LayoutAffecting`] → `paint_dirty + layout_dirty +
//!   accessibility_dirty` (bounds may move, AT-tree must update).
//! - [`FieldTag::PaintOnly`] → `paint_dirty` (visual only; size unchanged).
//!
//! Every edge in the widget-
//! side subscription index carries a `FieldTag` so the propagation step
//! in `signal.set(...)` can union-by-strongest across multiple edges:
//! when a widget has BOTH a `LayoutAffecting` edge AND a `PaintOnly`
//! edge to the same signal, the `LayoutAffecting` branch dominates.
//!
//! # Layering rationale
//!
//! `FieldTag` lives in `openapp-signals`, not in `openapp-style` next to
//! [`StyleField`] + `classify(...)` (the style-field → tag mapping
//! table). The widget read-tracking pipeline needs `FieldTag` to
//! be visible from `openapp-signals` because the bidirectional edge
//! index lives on `Graph.widget_to_signals: Vec<(SignalKey, FieldTag)>`
//! and the widget-tracking-stack thread-local stores
//! `Vec<(WidgetId, FieldTag)>`. Since `openapp-style` already depends on
//! `openapp-signals` (for `Signal<Theme>` system-theme bridge), the
//! `signals → style` direction would create a dependency cycle.
//!
//! So the **`FieldTag` enum itself** lives in
//! `openapp-signals` (the lower-layer crate, which is the natural home
//! for a dirty-bit classifier — `FieldTag` is reactive-runtime semantics,
//! not style semantics). `openapp-style` re-exports `FieldTag` via
//! `pub use openapp_signals::FieldTag` for its callers. The `StyleField`
//! enum + `classify(...)` mapping
//! table stay in `openapp-style` because they are genuinely style-domain
//! (they map every `Style::*` field to its `FieldTag`).

/// Whether changing a signal-driven field requires relayout
/// ([`FieldTag::LayoutAffecting`]) or only repaint
/// ([`FieldTag::PaintOnly`]).
///
/// Carried on every `(WidgetId, SignalKey)` edge in the widget-side
/// subscription index. Wired into the dirty-bit decision in the
/// propagation walk over `signal.set(...)` subscribers.
///
/// # Union-by-strongest
///
/// A widget may have BOTH a `LayoutAffecting` edge AND a `PaintOnly`
/// edge to the same signal (e.g., reads it from both `paint()` and
/// `layout()` bodies — two distinct edges per the (W, S, FieldTag)
/// triple). On signal write, the propagation
/// takes the strongest branch: if ANY edge for the widget is
/// `LayoutAffecting`, the widget is treated as layout-dirty (which
/// implies paint-dirty and accessibility-dirty too). The `PaintOnly`
/// edge is subsumed.
///
/// # Where it is set and read
///
/// The widget runtime populates the edges with the
/// correct tag from `paint_subtree` / `layout_subtree` push-discipline.
/// The propagation walk consumes the tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FieldTag {
    /// Field changes require relayout (and downstream repaint + a11y).
    LayoutAffecting,
    /// Field changes require repaint only; layout is preserved.
    PaintOnly,
    /// Field changes require an AccessKit republish only; layout + paint
    /// are preserved.
    ///
    /// The route for a pure accessibility-flag user-dirty
    /// (`Widget::mark_dirty(layout=false, paint=false, accessibility=true)`):
    /// the widget mutated AX-relevant state (e.g. a canvas widget whose
    /// `accessibility()` name changed from a tick callback) OUTSIDE the
    /// signal graph and outside any visual/layout change. The drain
    /// (`Runtime::apply_pending_signal_dirty`) flips ONLY the per-widget
    /// `accessibility_dirty` bit (`dirty.rs` `mark_accessibility`) — the
    /// SOLE gate the incremental AccessKit publish
    /// keys on — and inserts the widget
    /// into the per-window `ax_dirty_set` when it has a published AX node,
    /// so the next publish re-reads its `accessibility()`.
    AccessibilityOnly,
    /// Field changes require geometry RE-PREPARATION only — NO dirty bit is
    /// owed at all (paint, layout and accessibility are all preserved).
    ///
    /// The route for a widget that owns a NARROW damage channel and re-paints
    /// itself over targeted rects (`EventCtx::damage_rect` /
    /// `MountedNode::damage_rect`) rather than through a whole-widget paint-dirty
    /// bit — the code-editor tier (`CodeArea`, `RichDocArea`). Such a widget's
    /// `prepare_geometry` body reads its caret / anchor / version signals with
    /// `get()` so a change RE-PREPARES the authoritative geometry (caret
    /// placement, scroll-into-view). Tagging those reads `PaintOnly` — as an
    /// ordinary geometry-preparation subscription does — whole-marks the widget
    /// on every caret move, unioning over the narrow band the widget already
    /// raised and defeating targeted damage entirely (the seam-#4 regression).
    /// `ContentScoped` keeps the re-preparation trigger (the write still bumps
    /// the widget-invalidation revision) while flipping NO dirty bit, so the
    /// widget's own damage channel is the sole authority on which pixels change.
    /// A widget WITHOUT a narrow channel keeps `PaintOnly` geometry-preparation
    /// tracking and still whole-marks.
    ///
    /// It is the WEAKEST tag: `Self::bits` is `(false, false, false)`, so
    /// `minimal_cover` surfaces it ONLY when a signal has no stronger edge
    /// for the widget — a signal ALSO read from `paint()` (`PaintOnly`) or
    /// `layout()` (`LayoutAffecting`) keeps that stronger tag and whole-/
    /// layout-marks as before.
    ContentScoped,
    /// A RUNTIME read of a node's INTERACTION declaration — today exactly one:
    /// the node's own disabled input (`Widget::disabled_source`), read by the
    /// runtime's DISABLED producer before the tab ring is built.
    ///
    /// A change moves pixels (the disabled look) and the accessibility tree
    /// (`disabled`), and changes focus eligibility — but NEVER geometry, so it
    /// owes paint + accessibility and never a relayout: a relayout per
    /// enable / disable toggle would be a regression against the incremental
    /// layout. The producer runs on every real frame, so the
    /// paint dirty bit alone guarantees the frame that re-derives the bit.
    ///
    /// What may be tagged with it: only runtime-owned interaction bits whose
    /// change moves pixels and AX but no geometry. A widget's own style,
    /// content or layout reads never use it.
    ///
    /// `minimal_cover` canonicalises it into its bits — `PaintOnly` +
    /// `AccessibilityOnly` — before an entry is queued, so a drain never sees
    /// it; the tag exists so the edge SAYS why it was taken.
    InteractionState,
}

impl FieldTag {
    /// The dirty bits this tag flips, as `(paint, layout, accessibility)`.
    const fn bits(self) -> (bool, bool, bool) {
        match self {
            FieldTag::LayoutAffecting => (true, true, true),
            FieldTag::PaintOnly => (true, false, false),
            FieldTag::AccessibilityOnly => (false, false, true),
            // Re-preparation only — no dirty bit. The write still bumps the
            // widget-invalidation revision (which drives geometry re-prep);
            // the owning widget's narrow damage channel governs the pixels.
            FieldTag::ContentScoped => (false, false, false),
            // Pixels + AX, never geometry (card `w3-05`).
            FieldTag::InteractionState => (true, false, true),
        }
    }
}

/// The MINIMAL set of tags covering the union of `tags`' dirty bits.
///
/// # Why this is not a `reduce` to one tag
///
/// A `reduce(|a, b| if a == LayoutAffecting { a } else { b })` over a
/// widget's whole edge set for one signal —
/// "keep `LayoutAffecting`, otherwise take the RIGHTMOST" — is a join on
/// a TWO-variant lattice only, and `FieldTag` has
/// more variants: `PaintOnly` = `{paint}` and `AccessibilityOnly` =
/// `{accessibility}` are INCOMPARABLE — neither subsumes the other — so the
/// fold would silently keep whichever was registered last and DROP the other bit.
///
/// A `Label` that reads one text signal from both `paint()` (pushing
/// `PaintOnly`) and `accessibility()` (pushing `AccessibilityOnly`) would land in
/// exactly that state: whichever pass ran last would decide which bit the next write
/// flipped. With the a11y edge registered last the widget would stop repainting
/// entirely — the AT tree would update and the pixels would not.
///
/// # Why a MINIMAL COVER and not a promotion to `LayoutAffecting`
///
/// There is no `FieldTag` variant meaning exactly `{paint, accessibility}`.
/// Promoting the incomparable pair to `LayoutAffecting` would be lossless in
/// the sense that no bit is dropped, but it flips the LAYOUT bit too — forcing
/// a relayout that neither edge asked for, on every write, for the very shape
/// (a label's text driving both its glyph run and its AX name) that is most
/// common. So instead the union is expressed as the SMALLEST set of tags that
/// covers it, and the queue carries one entry per tag. The pending-widget-dirty
/// queue's own contract already blesses this: duplicate entries for one widget
/// are harmless because the consumer's per-bit `Cell::set` is idempotent.
///
/// The single-tag outcomes are unchanged, which is what keeps
/// `spec_spec-surface_propagate_union_by_strongest.rs` green: any edge set
/// containing a `LayoutAffecting` covers all three bits and therefore reduces
/// to EXACTLY ONE `LayoutAffecting` entry, subsuming a sibling `PaintOnly`
/// exactly as before.
///
/// Returns an empty vec for an empty input.
pub(crate) fn minimal_cover(tags: impl Iterator<Item = FieldTag>) -> Vec<FieldTag> {
    let (mut paint, mut layout, mut a11y) = (false, false, false);
    let mut any = false;
    for t in tags {
        any = true;
        let (p, l, a) = t.bits();
        paint |= p;
        layout |= l;
        a11y |= a;
    }
    if !any {
        return Vec::new();
    }
    // `LayoutAffecting` is the only variant carrying the layout bit, and it
    // carries all three — so the moment layout is owed it is both necessary
    // and sufficient on its own.
    if layout {
        return vec![FieldTag::LayoutAffecting];
    }
    let mut out = Vec::with_capacity(2);
    if paint {
        out.push(FieldTag::PaintOnly);
    }
    if a11y {
        out.push(FieldTag::AccessibilityOnly);
    }
    // Only content-scoped edges contributed (every real tag carries at least
    // one bit, so an empty `out` with `any` set means the sole edges were
    // `ContentScoped`). No dirty bit is owed, but the write MUST still surface
    // ONE entry so the propagator bumps the widget-invalidation revision that
    // drives geometry re-preparation. Its `bits()` are all-false, so the apply
    // step is a no-op — the owning widget's narrow damage channel governs the
    // pixels. When a stronger edge is present `out` is non-empty and the
    // content-scoped edge is subsumed (D2).
    if out.is_empty() {
        return vec![FieldTag::ContentScoped];
    }
    out
}

#[cfg(test)]
mod interaction_state_tests {
    use super::*;

    /// The interaction tag owes paint + AX and never geometry,
    /// and is canonicalised into exactly those two before a drain sees it.
    #[test]
    fn interaction_state_is_paint_and_accessibility_never_layout() {
        assert_eq!(FieldTag::InteractionState.bits(), (true, false, true));
        assert_eq!(
            minimal_cover([FieldTag::InteractionState].into_iter()),
            vec![FieldTag::PaintOnly, FieldTag::AccessibilityOnly]
        );
        // A layout edge on the same signal still subsumes it — one entry.
        assert_eq!(
            minimal_cover([FieldTag::InteractionState, FieldTag::LayoutAffecting].into_iter()),
            vec![FieldTag::LayoutAffecting]
        );
    }
}
