//! Damage-pipeline hardening — HOLE #6: the `skip_self` EDGE-TOUCH
//! boundary.
//!
//! ════════════════════════════════════════════════════════════════════
//! Why this file exists
//! ════════════════════════════════════════════════════════════════════
//!
//! The widget-side fast-skip filter in `paint_subtree`
//! (`crates/openapp-widget/src/runtime.rs`) reads:
//!
//! ```ignore
//! let skip_self = ctx
//!     .damage_rect
//!     .is_some_and(|damage| !rect.intersects(damage));
//! ```
//!
//! and [`openapp_geo::Rect::intersects`]
//! (`crates/openapp-geo/src/rect.rs` ~line 119) uses STRICT `<`:
//!
//! ```ignore
//! ax0 < bx1 && bx0 < ax1 && ay0 < by1 && by0 < ay1
//! ```
//!
//! So a clean widget whose bounds EXACTLY touch the damage rect's edge
//! (they share a boundary coordinate but overlap on ZERO area) does NOT
//! intersect → `skip_self` is `true` → the widget's paint body is
//! SKIPPED. No existing engaged test pins the touching boundary; every
//! engaged fixture leaves a comfortable gap (e.g. the §-multirect file's
//! clean leaves sit at `x >= 200` away from a `(10,10)..(80,30)` damage
//! bbox), so a `<`→`<=` mutation in `Rect::intersects` would survive.
//!
//! This file builds a tree with ONE dirty leaf that produces a known
//! single damage rect, plus clean leaves placed so:
//!   - one is EXACTLY edge-adjacent to the damage rect (shares the
//!     boundary x-coordinate, zero overlap) → MUST be skipped, and
//!   - one OVERLAPS the damage rect by 1px → MUST paint (the other side
//!     of the boundary, proving the skip is a knife-edge, not a
//!     blanket "everything far is skipped").
//!
//! ════════════════════════════════════════════════════════════════════
//! Mutation-resistance (by construction)
//! ════════════════════════════════════════════════════════════════════
//!
//! A `<`→`<=` mutant in `Rect::intersects` makes a zero-overlap edge
//! touch count as an intersection → the edge-adjacent clean leaf would
//! then paint → the "ABSENT" assertion turns RED. The 1px-overlap leaf
//! is the live control: it must paint under the real `<` too, so the
//! test does not merely assert "no clean leaf ever paints".
//!
//! A FLAG-OFF negative control proves the skip assertion is non-trivial:
//! with `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` unset the runtime zeroes
//! `damage_rect`, `skip_self` is always false, and the SAME fixture
//! paints the edge-adjacent leaf. Its absence under the engaged flag is
//! therefore caused by the skip gate, not by the leaf never painting.
//!
//! ════════════════════════════════════════════════════════════════════
//! Harness (reused from `damage_engaged_multirect_bounded.rs`)
//! ════════════════════════════════════════════════════════════════════
//!
//! `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` is process-global env read at
//! paint time. Every set/unset critical section is held under a
//! file-local [`ENV_LOCK`] mutex for the whole frame-drive, and every
//! frame is funneled through a singleton worker thread (`on_main`) for
//! the `openapp-signals` thread-affinity contract. `MockPainter`'s side
//! channels capture the clip-rect slices, the clears, and each leaf's
//! solid `fill_rect` tag (the "I painted" witness).

#![deny(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{
    PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};

// ── env critical-section lock (HARD RULE #4) ──────────────────────────
//
// Held for the ENTIRE duration of each `drive_frame` call (set → paint →
// remove). Recovered via `into_inner` on poison so a prior RED witness
// that panicked while holding it can't mask THIS fn's failure.
static ENV_LOCK: Mutex<()> = Mutex::new(());

const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────

use openapp_test_worker::on_main;

// ── Local recording painter (the band-aid-immune observer) ────────────

/// The read helpers over MockPainter's damage-clip side channels (U5-13).
trait ClipReads {
    fn all_clip_rects(&self) -> Vec<Rect>;
    fn tag_count(&self, tag: Color) -> usize;
    fn tag_present(&self, tag: Color) -> bool;
}
impl ClipReads for MockPainter {
    /// All clip rects flattened across every call.
    fn all_clip_rects(&self) -> Vec<Rect> {
        self.damage_clips.iter().flatten().copied().collect()
    }

    /// Count of solid `fill_rect`s recorded carrying `tag`.
    fn tag_count(&self, tag: Color) -> usize {
        self.fill_rect_colors()
            .iter()
            .filter(|c| **c == tag)
            .count()
    }

    /// True iff `tag` was recorded at least once.
    fn tag_present(&self, tag: Color) -> bool {
        self.tag_count(tag) > 0
    }
}
// ── Fixture widgets (same shape as the §-multirect file) ──────────────

/// A leaf that reads ONE signal in `paint()` (a `PaintOnly` edge) and
/// emits a uniquely-colored solid `fill_rect` tag. A `signal.set()` on
/// this leaf's signal flips ITS paint_dirty bit only.
struct GridLeaf {
    signal: Signal<u32>,
    tag: Color,
    size: Size,
}

impl Renderable for GridLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        let _ = self.signal.get();
        ctx.painter.fill_rect(bounds, &Paint::Solid(self.tag));
    }
}

impl Widget for GridLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "GridLeaf"
    }
}

/// A root that places leaves at FIXED parent-local rects. Mirrors the
/// `Container` SA32 pre-measure protocol (pre-measure each child +
/// the ADR §(e) post-solve placement hook, in `children()` order).
struct GridRoot {
    pending: Vec<(
        Box<dyn Widget>,
        openapp_geo::space::Rect<openapp_geo::space::Local>,
    )>,
    placed: Vec<(
        WidgetId,
        openapp_geo::space::Rect<openapp_geo::space::Local>,
    )>,
}

impl GridRoot {
    fn new(
        children: Vec<(
            Box<dyn Widget>,
            openapp_geo::space::Rect<openapp_geo::space::Local>,
        )>,
    ) -> Self {
        Self {
            pending: children,
            placed: Vec::new(),
        }
    }
}

impl Renderable for GridRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Root paints nothing of its own — only leaves emit tags.
    }
}

impl Widget for GridRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "GridRoot"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        for (id, _rect) in &self.placed {
            out.push(*id);
        }
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let pending = std::mem::take(&mut self.pending);
        for (child, rect) in pending {
            let (id, _h) = arena.insert_dyn(child);
            self.placed.push((id, rect));
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        // P4.15.14-a2 — enroll in the post-solve structural-placement pass
        // (ADR §(e)/ruling #8: the driver-independent successor to the
        // retired `__lay_out_children` placement Vec). Children EMPTY —
        // the placement is supplied post-solve by `structural_placement`.
        Some(TaffyStyleContribution::structural(
            openapp_widget::OwnSize::Auto,
            Vec::new(),
        ))
    }
    fn structural_placement(
        &self,
        _direction: openapp_geo::LayoutDirection,
        _cascade: &openapp_style::ComputedStyle,
        _own_solved_size: Size,
        _solved_children: &[openapp_widget::SolvedChild],
    ) -> Option<StructuralPlacement> {
        // The SAME explicit caller-provided parent-local rects the retired
        // `__lay_out_children` override returned, re-stamped post-solve by
        // the connected structural-placement pass (a placement for an id
        // no longer live is skipped by the pass).
        Some(StructuralPlacement::new(
            self.placed
                .iter()
                .map(|&(id, rect)| StructuralChildPlacement::new(id, rect))
                .collect(),
        ))
    }
}

// ── Shared frame driver ───────────────────────────────────────────────

struct FrameOutcome {
    recorder: MockPainter,
    /// Absolute bounds of every leaf, in placement order.
    leaf_bounds: Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
    /// Count of paint-dirty leaves after the writes were flushed.
    dirty_leaf_count: usize,
}

struct LeafSpec {
    rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    tag: Color,
}

/// Build a grid fixture, run a warm-up layout+paint (registers the
/// PaintOnly edges + clears dirty bits), write the signals named in
/// `dirty_indices`, flush, then paint a SECOND frame through a fresh
/// `MockPainter` under the requested flag state — THAT is the observed
/// frame. The env var lives entirely inside the held `ENV_LOCK` on the
/// singleton worker thread.
#[allow(unsafe_code)]
fn drive_frame(
    window: Size,
    leaves: Vec<LeafSpec>,
    dirty_indices: &[usize],
    flag_on: bool,
) -> FrameOutcome {
    let _env_guard = ENV_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // Capture the prior process env so we restore it (not blindly unset)
    // after the frame — the partial-repaint default is now ON, so an unset
    // would re-engage the flag and leak ON into sibling tests.
    let saved = std::env::var(ENV_FLAG).ok();
    let scope = SignalScope::new();
    let dirty_indices = dirty_indices.to_vec();
    let outcome = scope.run(|| {
        let signals: Vec<Signal<u32>> = leaves.iter().map(|_| Signal::new(0u32)).collect();

        let children: Vec<(
            Box<dyn Widget>,
            openapp_geo::space::Rect<openapp_geo::space::Local>,
        )> = leaves
            .iter()
            .enumerate()
            .map(|(i, spec)| {
                let leaf = GridLeaf {
                    signal: signals[i].clone(),
                    tag: spec.tag,
                    size: spec.rect.size,
                };
                (Box::new(leaf) as Box<dyn Widget>, spec.rect)
            })
            .collect();

        let root = GridRoot::new(children);

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(66).unwrap()));
        let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
        runtime.set_root(root_id);

        // ── Frame 0: register PaintOnly edges + clear dirty bits. ──
        runtime.layout(window);
        {
            // Warm-up plain whole-tree paint: OFF must be EXPLICIT now that
            // unset == ON.
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
            let mut warmup = MockPainter::new();
            runtime.paint(&mut warmup);
        }

        let mut child_ids: Vec<WidgetId> = Vec::new();
        runtime
            .arena()
            .get(root_id)
            .expect("root present")
            .children(&mut child_ids);
        assert_eq!(
            child_ids.len(),
            leaves.len(),
            "fixture: GridRoot must register exactly {} children",
            leaves.len()
        );
        let leaf_bounds: Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> = child_ids
            .iter()
            .map(|id| {
                runtime
                    .bounds_for_test_support()
                    .get(*id)
                    .expect("leaf must be bounded after layout")
            })
            .collect();

        // ── Write the targeted signals → flip paint_dirty on them. ──
        for &i in &dirty_indices {
            signals[i].set(1);
        }
        let _ = runtime.flush_signals();

        let dirty_leaf_count = child_ids
            .iter()
            .filter(|id| {
                runtime
                    .arena()
                    .dirty_bits_for(**id)
                    .expect("leaf must have a sidecar entry")
                    .paint_dirty()
            })
            .count();

        // ── Frame 1: the OBSERVED frame. ──
        if flag_on {
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
        } else {
            // OFF must be EXPLICIT now that unset == ON.
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
        }
        let mut recorder = MockPainter::new();
        runtime.paint(&mut recorder);

        FrameOutcome {
            recorder,
            leaf_bounds,
            dirty_leaf_count,
        }
    });
    // Restore the prior process env so no flag state leaks to sibling tests
    // in this binary (critical now that the default is ON).
    match saved {
        // SAFETY: nextest process-per-test; no concurrent env readers
        Some(v) => unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, v) },
        // SAFETY: nextest process-per-test; no concurrent env readers
        None => unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) },
    }
    outcome
}

// ── Tag palette ───────────────────────────────────────────────────────

const TAG_DIRTY: Color = Color::rgba(0xA0, 0x00, 0x00, 0xFF);
/// The clean leaf whose LEFT edge exactly touches the damage rect's
/// RIGHT edge (zero overlap). Under strict `<` intersects → MUST skip.
const TAG_EDGE_TOUCH: Color = Color::rgba(0x00, 0xB0, 0x00, 0xFF);
/// The clean leaf overlapping the damage rect by 1px → MUST paint.
const TAG_OVERLAP_1PX: Color = Color::rgba(0x00, 0x00, 0xC0, 0xFF);
/// A far-away clean leaf — always skipped under the flag (coarse sanity).
const TAG_FAR: Color = Color::rgba(0xD0, 0xD0, 0x00, 0xFF);

const WINDOW: Size = Size {
    width: 1000.0,
    height: 1000.0,
};

/// Layout (single dirty leaf → single damage rect; no movement, no
/// removal, so the DamageSet's bounding rect == the dirty leaf's bounds):
///
///   - dirty       → (10, 10, 20, 20)   ⇒ damage bbox = x:[10,30] y:[10,30]
///   - edge-touch  → (30, 10, 20, 20)   ⇒ left edge x=30 == damage right
///     edge x=30, zero overlap ⇒ SKIP
///   - overlap-1px → (29, 10, 20, 20)   ⇒ left edge x=29 < damage right
///     edge x=30, 1px overlap   ⇒ PAINT
///   - far         → (500, 500, 20, 20) ⇒ no overlap                 ⇒ SKIP
///
/// All clean leaves share the dirty leaf's y-band [10,30] so the
/// boundary under test is purely the x-axis edge — only the x term of
/// `intersects` distinguishes edge-touch (skip) from 1px-overlap (paint).
fn edge_touch_leaves() -> Vec<LeafSpec> {
    vec![
        // 0: the only dirty leaf.
        LeafSpec {
            rect: openapp_geo::space::Rect::new(10.0, 10.0, 20.0, 20.0),
            tag: TAG_DIRTY,
        },
        // 1: edge-adjacent clean leaf (left edge == damage right edge).
        LeafSpec {
            rect: openapp_geo::space::Rect::new(30.0, 10.0, 20.0, 20.0),
            tag: TAG_EDGE_TOUCH,
        },
        // 2: 1px-overlap clean leaf (left edge one px inside damage).
        LeafSpec {
            rect: openapp_geo::space::Rect::new(29.0, 10.0, 20.0, 20.0),
            tag: TAG_OVERLAP_1PX,
        },
        // 3: far-away clean leaf.
        LeafSpec {
            rect: openapp_geo::space::Rect::new(500.0, 500.0, 20.0, 20.0),
            tag: TAG_FAR,
        },
    ]
}

// Only leaf 0 is dirtied → a single damage rect == leaf 0's bounds.
const DIRTY_IDX: &[usize] = &[0];

// ════════════════════════════════════════════════════════════════════
// Test: engaged flag — the edge-touch clean leaf is SKIPPED, the
// 1px-overlap clean leaf is PAINTED. This is the knife-edge boundary.
// ════════════════════════════════════════════════════════════════════

#[test]
fn damage_engaged_edge_touch_clean_leaf_is_skipped_overlap_leaf_paints() {
    on_main(|| {
        let out = drive_frame(
            WINDOW,
            edge_touch_leaves(),
            DIRTY_IDX,
            /* flag_on = */ true,
        );
        let rec = &out.recorder;

        // Fixture sanity: exactly the single targeted leaf is dirty, so
        // the DamageSet's bounding rect equals that leaf's bounds.
        assert_eq!(
            out.dirty_leaf_count, 1,
            "fixture: exactly ONE leaf must be paint-dirty after the \
             PaintOnly write — got {}. A different count would change the \
             damage bbox and move the boundary under test.",
            out.dirty_leaf_count
        );

        let dirty_bounds = out.leaf_bounds[0];
        let edge_bounds = out.leaf_bounds[1];
        let overlap_bounds = out.leaf_bounds[2];

        // Geometry preconditions the test depends on (compute_damage_set
        // contributes only the single dirty leaf's bounds → bounding rect
        // == dirty_bounds). Pin them so a fixture/layout drift surfaces
        // here rather than as a confusing skip/paint assertion failure.
        assert_eq!(
            dirty_bounds,
            openapp_geo::space::Rect::new(10.0, 10.0, 20.0, 20.0),
            "fixture: dirty leaf bounds must be the known damage rect"
        );
        // The edge-touch leaf's LEFT edge must equal the damage rect's
        // RIGHT edge — strict-`<` intersects ⇒ zero-overlap touch ⇒ no
        // intersection.
        let damage_right = dirty_bounds.origin.x + dirty_bounds.size.width;
        assert_eq!(
            edge_bounds.origin.x, damage_right,
            "fixture: edge-touch leaf left edge ({}) must EXACTLY equal the \
             damage right edge ({damage_right})",
            edge_bounds.origin.x
        );
        assert!(
            !edge_bounds.intersects(dirty_bounds),
            "fixture: edge-touch leaf must NOT intersect the damage rect \
             (strict `<` boundary)"
        );
        assert!(
            overlap_bounds.intersects(dirty_bounds),
            "fixture: 1px-overlap leaf MUST intersect the damage rect"
        );

        // ── Engaged path fired (the multi-clip + clear ran). ──
        assert_eq!(
            rec.damage_clips.len(),
            1,
            "engaged path must call clip_to_damage_rects exactly once — saw \
             {} calls: {:?}",
            rec.damage_clips.len(),
            rec.damage_clips
        );
        // The damage clip must cover the dirty leaf.
        assert!(
            rec.all_clip_rects()
                .iter()
                .any(|r| identity_clip_intersects(*r, dirty_bounds)),
            "the damage clip must cover the dirty leaf {dirty_bounds:?}; clip \
             rects = {:?}",
            rec.all_clip_rects()
        );
        assert!(
            !rec.clears.is_empty(),
            "engaged path must call clear_active_clip under the damage clip"
        );

        // ── LOAD-BEARING: the edge-touch clean leaf is SKIPPED. ──
        // A `<`→`<=` mutant in Rect::intersects makes the zero-overlap
        // touch count as an intersection → skip_self false → this leaf
        // paints → assertion RED. This is the mutation the hole leaves
        // uncovered.
        assert!(
            !rec.tag_present(TAG_EDGE_TOUCH),
            "HOLE #6: the clean leaf whose edge EXACTLY touches the damage \
             rect (zero overlap) must be SKIPPED by skip_self — its tag \
             {TAG_EDGE_TOUCH:?} is PRESENT. Rect::intersects uses strict `<`; \
             a `<`→`<=` mutant would make the touch intersect and this leaf \
             paint. Recorded fills = {:?}",
            rec.fill_rect_colors()
        );

        // ── Live control: the 1px-OVERLAP clean leaf DOES paint. ──
        // Proves the skip is a knife-edge at the boundary, not a blanket
        // "every clean leaf is skipped". Exactly once.
        assert_eq!(
            rec.tag_count(TAG_OVERLAP_1PX),
            1,
            "the clean leaf that OVERLAPS the damage rect by 1px must paint \
             exactly once (the other side of the boundary) — tag \
             {TAG_OVERLAP_1PX:?} count != 1. fills = {:?}",
            rec.fill_rect_colors()
        );

        // The dirty leaf painted exactly once.
        assert_eq!(
            rec.tag_count(TAG_DIRTY),
            1,
            "dirty leaf (inside damage) must paint exactly once — fills = {:?}",
            rec.fill_rect_colors()
        );

        // The far-away clean leaf is skipped (coarse sanity).
        assert!(
            !rec.tag_present(TAG_FAR),
            "far-away clean leaf must be skipped — tag {TAG_FAR:?} present. \
             fills = {:?}",
            rec.fill_rect_colors()
        );
    });
}

// ════════════════════════════════════════════════════════════════════
// Negative control: flag OFF — the edge-touch leaf DOES paint (and every
// clean leaf paints), so the engaged skip assertion above is non-trivial.
// ════════════════════════════════════════════════════════════════════

#[test]
fn damage_flag_off_edge_touch_leaf_paints_no_damage_clip() {
    on_main(|| {
        let out = drive_frame(
            WINDOW,
            edge_touch_leaves(),
            DIRTY_IDX,
            /* flag_on = */ false,
        );
        let rec = &out.recorder;

        assert_eq!(
            out.dirty_leaf_count, 1,
            "fixture: exactly one leaf must be paint-dirty — got {}",
            out.dirty_leaf_count
        );

        // With the flag OFF the runtime zeroes damage_rect → skip_self is
        // always false → EVERY leaf paints, INCLUDING the edge-touch leaf.
        // This is what makes the engaged-test skip assertion non-vacuous:
        // same fixture, same dirty set, but the edge-touch tag is PRESENT
        // here and ABSENT under the flag.
        assert!(
            rec.tag_present(TAG_EDGE_TOUCH),
            "negative control: the edge-touch leaf MUST paint with the flag \
             OFF (no skip_self). Its absence here would make the engaged \
             skip assertion vacuous. fills = {:?}",
            rec.fill_rect_colors()
        );
        assert!(
            rec.tag_present(TAG_DIRTY)
                && rec.tag_present(TAG_OVERLAP_1PX)
                && rec.tag_present(TAG_FAR),
            "negative control: every leaf must paint with the flag OFF — \
             fills = {:?}",
            rec.fill_rect_colors()
        );

        // And NO damage multi-clip / clear-under-clip fires.
        assert!(
            rec.damage_clips.is_empty(),
            "negative control: NO clip_to_damage_rects with the flag OFF — \
             saw {:?}",
            rec.damage_clips
        );
        assert!(
            rec.clears.is_empty(),
            "negative control: NO clear_active_clip with the flag OFF — saw \
             {:?}",
            rec.clears
        );
    });
}

// This fixture has no mapping transform/scroll: native clips and committed bounds share the numeric oracle.
fn identity_clip_intersects(
    c: Rect,
    r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> bool {
    if c.size.width <= 0.0 || c.size.height <= 0.0 || r.size.width <= 0.0 || r.size.height <= 0.0 {
        return false;
    }
    let ax0 = c.origin.x;
    let ay0 = c.origin.y;
    let ax1 = ax0 + c.size.width;
    let ay1 = ay0 + c.size.height;
    let bx0 = r.origin.x;
    let by0 = r.origin.y;
    let bx1 = bx0 + r.size.width;
    let by1 = by0 + r.size.height;
    ax0 < bx1 && bx0 < ax1 && ay0 < by1 && by0 < ay1
}
