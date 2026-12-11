//! Damage-pipeline hardening — ENGAGED partial-repaint at SCALE with
//! MULTIPLE disjoint dirty regions.
//!
//! ════════════════════════════════════════════════════════════════════
//! Why this file exists
//! ════════════════════════════════════════════════════════════════════
//!
//! The prior audit found the ENGAGED partial-repaint path
//! (`OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT=1`) untested at scale:
//!
//!   - `seam_p4_10_19_partial-repaint-engaged-coverage.rs` engages the
//!     flag but with a TWO-leaf tree → a SINGLE-entry DamageSet. The
//!     `clip_to_damage_rects(&rects)` call with `rects.len() > 1` (the
//!     multi-clip path) is never exercised, and there is no proof that
//!     the damage area is BOUNDED relative to the window.
//!   - `tests/phase3_dirty_tracking_at_scale.rs` builds a large tree but
//!     never sets the flag (the gate never engages), and its only upper
//!     bound is a structurally-unreachable `max_w <= 2 * WINDOW_W` —
//!     true of EVERY possible damage rect, so a "single write damages
//!     the whole window" mutant passes it.
//!
//! This file drives a LARGE widget tree (a grid of independently-dirtied
//! leaves) through the PRODUCTION `Runtime::paint` with the flag ON, via
//! the same recording-`Painter` pattern as the §7.5 engaged seam, and
//! pins three properties the existing tests miss:
//!
//!   (a) MULTI-RECT — dirty 2+ leaves in DISJOINT subtrees → the
//!       computed `DamageSet` keeps >1 disjoint rect AND
//!       `clip_to_damage_rects` is invoked with a slice whose `len() > 1`
//!       (the multi-clip-len>1 branch is finally exercised).
//!   (b) BOUNDED — total damage area is FAR less than the window area and
//!       far-away CLEAN leaves' `paint()` bodies are SKIPPED. A mutant
//!       where `compute_damage_set` returns a full-window rect (or where
//!       the dirty propagation marks every widget) FAILS this because
//!       the clean-leaf tags would then be present and the recorded
//!       damage-clip union would span the window.
//!   (c) 80% COLLAPSE — dirty enough leaf area to cross the 80% threshold
//!       → the runtime gate collapses to a SINGLE full-window rect
//!       (`is_full_repaint`), the multi-clip path is BYPASSED (the
//!       runtime's gate skips the clip in the full-repaint state), and
//!       ALL leaves paint. This is the boundary no engaged test crosses.
//!
//! Plus a FLAG-OFF negative control (the bounded/skip assertions are
//! non-trivial only because the same fixture paints every clean leaf when
//! the flag is off).
//!
//! # The recorder
//!
//! `clip_to_damage_rects` / `clear_active_clip` are default-impl no-ops on
//! the `Painter` trait; `MockPainter` records them in its `damage_clips` /
//! `clears` side channels (U5-13): every clip-rect slice, every clear
//! colour, and — through `fill_rect_colors()` — every per-leaf solid
//! `fill_rect` tag.
//!
//! # env is process-global → file-local Mutex critical section
//!
//! `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` is read via `std::env::var` at
//! paint time, which is process-global. `cargo nextest` isolates each
//! test in its own process, but `cargo test` runs the binary's test fns
//! as THREADS of one process; to stay correct under BOTH runners every
//! env set/unset critical section is guarded by the file-local
//! [`ENV_LOCK`] mutex (acquired for the whole frame-drive) AND every
//! frame is additionally serialized onto a singleton worker thread for
//! the `openapp-signals` thread-affinity contract.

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
// remove). Guarantees no two tests in this binary observe each other's
// env-var state even under the `cargo test` thread-per-fn model.
static ENV_LOCK: Mutex<()> = Mutex::new(());

const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────
//
// Mirrors `seam_p4_10_19_partial-repaint-engaged-coverage.rs`. The
// `openapp-signals` runtime is thread-affine; every signal touch must
// happen on one dedicated thread. The ENV_LOCK is acquired INSIDE the
// job (on the worker thread) so the lock + the env mutation + the paint
// all happen on the same thread and serialize against each other.

use openapp_test_worker::on_main;

// ── The recording painter (the band-aid-immune observer) ──────────────
//
// `MockPainter`'s side channels capture:
//   - every `clip_to_damage_rects` CALL as one `Vec<Rect>` (so we can
//     assert a single call carried `len() > 1`),
//   - every `clear_active_clip` color,
//   - every solid `fill_rect` color (the per-leaf "I painted" tag).

/// The read helpers over MockPainter's damage-clip side channels (U5-13).
trait ClipReads {
    fn all_clip_rects(&self) -> Vec<Rect>;
    fn tag_count(&self, tag: Color) -> usize;
    fn tag_present(&self, tag: Color) -> bool;
    fn clip_bounding_union(&self) -> Option<Rect>;
}
impl ClipReads for MockPainter {
    /// All clip rects flattened across every call (assertion helpers).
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

    /// Bounding union of every recorded clip rect, or `None` if no clip.
    fn clip_bounding_union(&self) -> Option<Rect> {
        let rects = self.all_clip_rects();
        let mut iter = rects.into_iter();
        let first = iter.next()?;
        let mut min_x = first.origin.x;
        let mut min_y = first.origin.y;
        let mut max_x = first.origin.x + first.size.width;
        let mut max_y = first.origin.y + first.size.height;
        for r in iter {
            min_x = min_x.min(r.origin.x);
            min_y = min_y.min(r.origin.y);
            max_x = max_x.max(r.origin.x + r.size.width);
            max_y = max_y.max(r.origin.y + r.size.height);
        }
        Some(openapp_geo::space::Rect {
            origin: openapp_geo::space::Point::new(min_x, min_y),
            size: Size {
                width: max_x - min_x,
                height: max_y - min_y,
            },
        })
    }
}
// ── Fixture widgets ───────────────────────────────────────────────────

/// A grid leaf. Reads ONE signal in `paint()` only (a `FieldTag::PaintOnly`
/// edge — the production signal-write + `flush_signals()` PaintOnly route)
/// and emits a uniquely-colored solid `fill_rect` tag. A `signal.set()`
/// on this leaf's signal flips ITS paint_dirty bit (and no sibling's).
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
        // Registering the read here makes a later `signal.set()` flip
        // paint_dirty on THIS leaf only.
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

/// A root that places an arbitrary number of leaves at FIXED, caller-
/// provided parent-local rects via the `structural_placement` post-solve
/// hook (P4.15.14-a2 — the ADR §(e) successor to the retired SA32
/// `__lay_out_children` pre-measure protocol), in the SAME order
/// `children()` returns the ids.
struct GridRoot {
    /// (widget, parent-local placement rect), consumed by
    /// `register_children`.
    pending: Vec<(
        Box<dyn Widget>,
        openapp_geo::space::Rect<openapp_geo::space::Local>,
    )>,
    /// Resolved (id, rect) pairs after registration.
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
        // Root paints nothing of its own — only leaves emit tags, so the
        // recorder's `fills` are unambiguous.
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

/// What one observed frame produced.
struct FrameOutcome {
    recorder: MockPainter,
    /// Absolute bounds of every leaf, in the order they were placed.
    leaf_bounds: Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>>,
    /// Count of paint-dirty leaves after the writes were flushed.
    dirty_leaf_count: usize,
}

/// Per-leaf spec for the fixture builder.
struct LeafSpec {
    rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    tag: Color,
}

/// Build a grid fixture, run a warm-up layout+paint (registers the
/// PaintOnly edges + clears dirty bits), then:
///   1. write the signals named in `dirty_indices` (each PaintOnly →
///      flips paint_dirty on exactly that leaf),
///   2. `flush_signals()` to drain the dirty queue into the arena,
///   3. paint a SECOND frame through a fresh `MockPainter` under the
///      requested flag state — THIS is the observed frame.
///
/// The env var is set/removed entirely inside the held `ENV_LOCK` on the
/// singleton worker thread.
#[allow(unsafe_code)]
fn drive_frame(
    window: Size,
    leaves: Vec<LeafSpec>,
    dirty_indices: &[usize],
    flag_on: bool,
) -> FrameOutcome {
    // Recover the guard even if a prior RED witness panicked while holding
    // the lock (council hole #8): `.expect` would re-panic on the poisoned
    // mutex and mask THIS fn's own failure. `into_inner` takes ownership of
    // the guard regardless of poison, matching seam_p4_10_19.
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
        // One signal per leaf so writes are individually addressable.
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

        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(77).unwrap()));
        let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
        runtime.set_root(root_id);

        // ── Frame 0: register PaintOnly edges + clear dirty bits. ──
        runtime.layout(window);
        {
            // Warm-up always painted with the flag OFF (plain whole-tree
            // paint) regardless of which test calls us. The default is now
            // ON, so OFF must be EXPLICIT ("0"), not an unset.
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
            let mut warmup = MockPainter::new();
            runtime.paint(&mut warmup);
        }

        // Resolve leaf ids + absolute bounds (post-layout).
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

        // ── Write the targeted signals → flip paint_dirty on those
        //    leaves only. ──
        for &i in &dirty_indices {
            signals[i].set(1);
        }
        let _ = runtime.flush_signals();

        // Count paint-dirty leaves the same way `compute_damage_set`
        // does — walk the leaf ids and count `paint_dirty`.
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

// ── Tag palette (each leaf gets a distinct solid color) ───────────────

const TAG_A: Color = Color::rgba(0xA0, 0x00, 0x00, 0xFF);
const TAG_B: Color = Color::rgba(0x00, 0xB0, 0x00, 0xFF);
const TAG_CLEAN_NEAR: Color = Color::rgba(0x00, 0x00, 0xC0, 0xFF);
const TAG_CLEAN_FAR_1: Color = Color::rgba(0xD0, 0xD0, 0x00, 0xFF);
const TAG_CLEAN_FAR_2: Color = Color::rgba(0x00, 0xE0, 0xE0, 0xFF);
const TAG_CLEAN_FAR_3: Color = Color::rgba(0xF0, 0x00, 0xF0, 0xFF);

/// A 1000×1000 window with a sparse grid of small leaves. Two leaves
/// (top-left cluster) are dirtied; the rest are far away and clean.
///
/// Layout rationale (the widget-side `skip_self` filter uses the damage
/// BOUNDING rect, so the bbox of the dirtied leaves must NOT cover the
/// clean leaves):
///   - dirty A  → (  10,  10, 20, 20)
///   - dirty B  → (  60,  10, 20, 20)   (50px gap from A → DISJOINT,
///     non-touching → 2 damage rects)
///   - bbox(A,B) = (10,10) .. (80,30) — a tiny corner of the window.
///   - clean leaves placed well OUTSIDE that bbox (x or y >= 200).
const WINDOW: Size = Size {
    width: 1000.0,
    height: 1000.0,
};

fn multirect_leaves() -> Vec<LeafSpec> {
    vec![
        // 0: dirty A
        LeafSpec {
            rect: openapp_geo::space::Rect::new(10.0, 10.0, 20.0, 20.0),
            tag: TAG_A,
        },
        // 1: dirty B (50px gap from A → disjoint + non-touching)
        LeafSpec {
            rect: openapp_geo::space::Rect::new(60.0, 10.0, 20.0, 20.0),
            tag: TAG_B,
        },
        // 2: clean, just below the bbox but still outside it (y=200)
        LeafSpec {
            rect: openapp_geo::space::Rect::new(10.0, 200.0, 20.0, 20.0),
            tag: TAG_CLEAN_NEAR,
        },
        // 3..5: clean, scattered across far corners
        LeafSpec {
            rect: openapp_geo::space::Rect::new(900.0, 10.0, 20.0, 20.0),
            tag: TAG_CLEAN_FAR_1,
        },
        LeafSpec {
            rect: openapp_geo::space::Rect::new(10.0, 900.0, 20.0, 20.0),
            tag: TAG_CLEAN_FAR_2,
        },
        LeafSpec {
            rect: openapp_geo::space::Rect::new(900.0, 900.0, 20.0, 20.0),
            tag: TAG_CLEAN_FAR_3,
        },
    ]
}

// The two dirtied leaves' indices into `multirect_leaves()`.
const DIRTY_IDX: &[usize] = &[0, 1];
// The clean leaves' tags, for the skip assertions.
const CLEAN_TAGS: &[Color] = &[
    TAG_CLEAN_NEAR,
    TAG_CLEAN_FAR_1,
    TAG_CLEAN_FAR_2,
    TAG_CLEAN_FAR_3,
];

// ════════════════════════════════════════════════════════════════════
// Test (a)+(b): MULTI-RECT + BOUNDED, flag ON.
// ════════════════════════════════════════════════════════════════════

#[test]
fn damage_engaged_multirect_clips_two_disjoint_and_skips_far_clean_leaves() {
    on_main(|| {
        let out = drive_frame(
            WINDOW,
            multirect_leaves(),
            DIRTY_IDX,
            /* flag_on = */ true,
        );
        let rec = &out.recorder;

        // Fixture sanity: exactly the two targeted leaves are dirty.
        assert_eq!(
            out.dirty_leaf_count, 2,
            "fixture: exactly the two targeted leaves must be paint-dirty \
             after the PaintOnly writes — got {}. A different count would \
             change the DamageSet shape and defeat (a)/(b).",
            out.dirty_leaf_count
        );

        let dirty_a = out.leaf_bounds[0];
        let dirty_b = out.leaf_bounds[1];

        // ── (a) MULTI-RECT ──────────────────────────────────────────
        // The runtime must call `clip_to_damage_rects` exactly once for
        // this frame, and that single call must carry MORE THAN ONE rect
        // (the two disjoint dirty leaves coalesce to two disjoint damage
        // rects; the multi-clip `len() > 1` branch is exercised).
        assert_eq!(
            rec.damage_clips.len(),
            1,
            "(a) engaged path must call clip_to_damage_rects exactly once \
             per frame — saw {} calls: {:?}",
            rec.damage_clips.len(),
            rec.damage_clips
        );
        let rects = &rec.damage_clips[0];
        assert!(
            rects.len() > 1,
            "(a) the DamageSet must keep >1 disjoint rect for two disjoint \
             dirty leaves — the multi-clip-len>1 branch must fire. clip rects \
             = {rects:?}. (A mutant that unions all damage into a single rect \
             collapses this to len==1.)"
        );
        // Each dirty leaf must be covered by SOME recorded clip rect.
        assert!(
            rects.iter().any(|r| identity_clip_intersects(*r, dirty_a)),
            "(a) a damage clip rect must cover dirty leaf A {dirty_a:?}; \
             rects = {rects:?}"
        );
        assert!(
            rects.iter().any(|r| identity_clip_intersects(*r, dirty_b)),
            "(a) a damage clip rect must cover dirty leaf B {dirty_b:?}; \
             rects = {rects:?}"
        );
        // The clear fired under the active damage clip.
        assert!(
            !rec.clears.is_empty(),
            "(a) engaged path must call clear_active_clip under the damage \
             clip — recorder saw ZERO clears."
        );

        // ── (b) BOUNDED ─────────────────────────────────────────────
        // Total clipped area must be FAR less than the window area. The
        // two 20×20 leaves contribute at most ~800 px²; the window is
        // 1,000,000 px². Require the clip union bbox to cover < 5% of the
        // window (the dirty cluster sits in the top-left ~80×30 corner).
        // A full-window-rect mutant blows straight past this.
        let union = rec
            .clip_bounding_union()
            .expect("(b) there must be at least one recorded clip rect");
        let window_area = (WINDOW.width as f64) * (WINDOW.height as f64);
        let union_area = (union.size.width as f64) * (union.size.height as f64);
        assert!(
            union_area < 0.05 * window_area,
            "(b) damage clip union {union:?} (area {union_area}) must be FAR \
             below 5% of the window area ({window_area}) — a full-window \
             damage mutant fails here."
        );

        // Far-away CLEAN leaves' paint bodies must be SKIPPED (their tags
        // never reach the recorder). This is the load-bearing bounded-skip
        // assertion: the `skip_self` gate suppressed them.
        for &clean_tag in CLEAN_TAGS {
            assert!(
                !rec.tag_present(clean_tag),
                "(b) a clean leaf outside the damage region must be SKIPPED \
                 by skip_self — its tag {clean_tag:?} is PRESENT. A mutant \
                 that marks every widget dirty (or returns a full-window \
                 damage rect) fails here. Recorded fills = {:?}",
                rec.fill_rect_colors()
            );
        }

        // The two dirty leaves DID paint (each exactly once).
        assert_eq!(
            rec.tag_count(TAG_A),
            1,
            "(b) dirty leaf A (inside damage) must paint exactly once — fills \
             = {:?}",
            rec.fill_rect_colors()
        );
        assert_eq!(
            rec.tag_count(TAG_B),
            1,
            "(b) dirty leaf B (inside damage) must paint exactly once — fills \
             = {:?}",
            rec.fill_rect_colors()
        );
    });
}

// ════════════════════════════════════════════════════════════════════
// Test (b'): FLAG-OFF negative control — every clean leaf paints, no clip.
// ════════════════════════════════════════════════════════════════════

#[test]
fn damage_engaged_multirect_flag_off_paints_every_leaf_with_no_damage_clip() {
    on_main(|| {
        let out = drive_frame(
            WINDOW,
            multirect_leaves(),
            DIRTY_IDX,
            /* flag_on = */ false,
        );
        let rec = &out.recorder;

        // Same fixture invariant as the engaged test.
        assert_eq!(
            out.dirty_leaf_count, 2,
            "fixture: exactly two leaves must be paint-dirty — got {}",
            out.dirty_leaf_count
        );

        // With the flag OFF, the runtime zeroes `damage_rect` → the
        // skip_self gate is suppressed → EVERY leaf paints, including the
        // far clean ones. THIS is what makes (b)'s skip assertions
        // non-trivial: the same fixture, same dirty set, but the clean
        // tags are present here and absent under the engaged flag.
        assert!(
            rec.tag_present(TAG_A) && rec.tag_present(TAG_B),
            "negative control: both dirty leaves must paint with the flag \
             OFF — fills = {:?}",
            rec.fill_rect_colors()
        );
        for &clean_tag in CLEAN_TAGS {
            assert!(
                rec.tag_present(clean_tag),
                "negative control: clean leaf {clean_tag:?} MUST also paint \
                 with the flag OFF (no skip_self). Its absence here would make \
                 the engaged-test skip assertions vacuous. fills = {:?}",
                rec.fill_rect_colors()
            );
        }

        // And NO damage multi-clip / clear-under-clip fires.
        assert!(
            rec.damage_clips.is_empty(),
            "negative control: NO clip_to_damage_rects must fire with the \
             flag OFF — saw {:?}",
            rec.damage_clips
        );
        assert!(
            rec.clears.is_empty(),
            "negative control: NO clear_active_clip must fire with the flag \
             OFF — saw {:?}",
            rec.clears
        );
    });
}

// ════════════════════════════════════════════════════════════════════
// Test (c): 80% COLLAPSE through the runtime gate, flag ON.
// ════════════════════════════════════════════════════════════════════

/// A small window tiled with large leaves whose SUMMED area exceeds 80%
/// of the window. The DamageSet's limit-3 fall-through must collapse the
/// set to a single full-window rect (`is_full_repaint`), the runtime gate
/// must BYPASS the multi-clip (its match arm excludes `is_full_repaint`),
/// and the widget-side `skip_self` (which uses the full-window bounding
/// rect) must let EVERY leaf paint.
///
/// Window 100×100 = 10,000 px². Nine 30×30 leaves on a 33px grid →
/// 9 × 900 = 8,100 px² = 81% > 80%. Disjoint (33px stride > 30px size),
/// all dirtied → DamageSet sums 8,100/10,000 = 0.81 → fall-through.
const COLLAPSE_WINDOW: Size = Size {
    width: 100.0,
    height: 100.0,
};

fn collapse_leaves() -> Vec<LeafSpec> {
    // Distinct tags per leaf so we can count that ALL nine painted.
    let palette = [
        Color::rgba(0x11, 0x00, 0x00, 0xFF),
        Color::rgba(0x22, 0x00, 0x00, 0xFF),
        Color::rgba(0x33, 0x00, 0x00, 0xFF),
        Color::rgba(0x44, 0x00, 0x00, 0xFF),
        Color::rgba(0x55, 0x00, 0x00, 0xFF),
        Color::rgba(0x66, 0x00, 0x00, 0xFF),
        Color::rgba(0x77, 0x00, 0x00, 0xFF),
        Color::rgba(0x88, 0x00, 0x00, 0xFF),
        Color::rgba(0x99, 0x00, 0x00, 0xFF),
    ];
    let mut out = Vec::with_capacity(9);
    for row in 0..3 {
        for col in 0..3 {
            let idx = row * 3 + col;
            out.push(LeafSpec {
                rect: openapp_geo::space::Rect::new(
                    (col as f32) * 33.0,
                    (row as f32) * 33.0,
                    30.0,
                    30.0,
                ),
                tag: palette[idx],
            });
        }
    }
    out
}

#[test]
fn damage_engaged_multirect_eighty_percent_collapse_to_full_repaint_paints_all_leaves() {
    on_main(|| {
        let leaves = collapse_leaves();
        let n = leaves.len();
        let all_tags: Vec<Color> = leaves.iter().map(|s| s.tag).collect();
        let all_idx: Vec<usize> = (0..n).collect();

        let out = drive_frame(COLLAPSE_WINDOW, leaves, &all_idx, /* flag_on = */ true);
        let rec = &out.recorder;

        // Fixture sanity: every leaf is dirty.
        assert_eq!(
            out.dirty_leaf_count, n,
            "fixture: all {n} leaves must be paint-dirty after writing every \
             signal — got {}",
            out.dirty_leaf_count
        );

        // ── (c) COLLAPSE ────────────────────────────────────────────
        // In the full-repaint state the runtime's gate match arm
        // (`!set.is_full_repaint()`) is false → the multi-clip is
        // BYPASSED. So `clip_to_damage_rects` must NOT fire even though
        // the flag is ON. The full-window clear from begin_frame_into
        // path covers the frame; clear_active_clip is also bypassed
        // because `partial_repaint_engaged` is true but the clip arm
        // didn't run — actually clear_active_clip IS still called when
        // the flag is on (it is gated only on the flag, not on the clip).
        // We assert the LOAD-BEARING collapse signal: no multi-clip.
        assert!(
            rec.damage_clips.is_empty(),
            "(c) at >80% damage the DamageSet collapses to full-repaint and \
             the runtime gate must BYPASS clip_to_damage_rects — but it \
             fired: {:?}. (If a partial multi-clip ran, the 80% fall-through \
             did not trip — a regression in DamageSet limit 3 or the gate's \
             is_full_repaint check.)",
            rec.damage_clips
        );

        // Every leaf must paint — the full-repaint state lets the
        // widget-side skip_self pass for all of them (its damage_rect is
        // the full window).
        for &tag in &all_tags {
            assert_eq!(
                rec.tag_count(tag),
                1,
                "(c) every leaf must paint exactly once under full-repaint \
                 collapse — tag {tag:?} count != 1. fills = {:?}",
                rec.fill_rect_colors()
            );
        }
        assert_eq!(
            rec.fill_rect_colors().len(),
            n,
            "(c) exactly {n} leaf fills expected under full-repaint (no skip, \
             no double-paint) — got {}. fills = {:?}",
            rec.fill_rect_colors().len(),
            rec.fill_rect_colors()
        );
    });
}

// ════════════════════════════════════════════════════════════════════
// Test (c-control): JUST-BELOW 80% stays multi-clip (boundary witness).
//
// Proves the collapse test's >80% trip is genuine: the same fixture
// shape with summed area BELOW the threshold keeps the multi-clip path
// engaged (so the collapse in test (c) is caused by crossing 80%, not by
// some unrelated full-repaint trigger).
// ════════════════════════════════════════════════════════════════════

fn below_threshold_leaves() -> Vec<LeafSpec> {
    // Same 3×3 / 33px grid but smaller 26×26 leaves:
    // 9 × 676 = 6,084 px² = 60.84% of 10,000 — below 80%.
    let palette = [
        Color::rgba(0x11, 0x10, 0x00, 0xFF),
        Color::rgba(0x22, 0x10, 0x00, 0xFF),
        Color::rgba(0x33, 0x10, 0x00, 0xFF),
        Color::rgba(0x44, 0x10, 0x00, 0xFF),
        Color::rgba(0x55, 0x10, 0x00, 0xFF),
        Color::rgba(0x66, 0x10, 0x00, 0xFF),
        Color::rgba(0x77, 0x10, 0x00, 0xFF),
        Color::rgba(0x88, 0x10, 0x00, 0xFF),
        Color::rgba(0x99, 0x10, 0x00, 0xFF),
    ];
    let mut out = Vec::with_capacity(9);
    for row in 0..3 {
        for col in 0..3 {
            let idx = row * 3 + col;
            out.push(LeafSpec {
                rect: openapp_geo::space::Rect::new(
                    (col as f32) * 33.0,
                    (row as f32) * 33.0,
                    26.0,
                    26.0,
                ),
                tag: palette[idx],
            });
        }
    }
    out
}

#[test]
fn damage_engaged_multirect_just_below_eighty_percent_stays_multi_clip() {
    on_main(|| {
        let leaves = below_threshold_leaves();
        let n = leaves.len();
        let all_idx: Vec<usize> = (0..n).collect();

        let out = drive_frame(COLLAPSE_WINDOW, leaves, &all_idx, /* flag_on = */ true);
        let rec = &out.recorder;

        assert_eq!(out.dirty_leaf_count, n, "fixture: all {n} leaves dirty");

        // Below the threshold the set stays multi-rect → the gate engages
        // the multi-clip exactly once.
        assert_eq!(
            rec.damage_clips.len(),
            1,
            "boundary: below 80% the set stays multi-rect and the gate must \
             engage clip_to_damage_rects once — saw {:?}. If this is empty, \
             the set collapsed to full-repaint BELOW the threshold (a \
             limit-3 regression that would make test (c) pass for the wrong \
             reason).",
            rec.damage_clips
        );
        // 9 disjoint 26×26 leaves all dirty → up to CAPACITY (8) rects
        // after the smallest-growth merge. Must be >1 (genuine multi-clip)
        // and never collapsed to a single rect.
        let rects = &rec.damage_clips[0];
        assert!(
            rects.len() > 1,
            "boundary: below-threshold damage must keep multiple disjoint \
             rects — got {rects:?}"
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

// ── The walk is cut to the damage rectangles, not the box around them ──

/// Two dirty leaves in opposite corners and a clean one between them: the
/// box around the damage covers the clean leaf, neither rectangle does.
fn corner_leaves() -> Vec<LeafSpec> {
    let leaf = |x: f32, y: f32, tag: Color| LeafSpec {
        rect: openapp_geo::space::Rect::new(x, y, 40.0, 40.0),
        tag,
    };
    vec![
        leaf(0.0, 0.0, TAG_A),
        leaf(900.0, 900.0, TAG_B),
        leaf(450.0, 450.0, TAG_CLEAN_NEAR),
    ]
}

/// A clean widget inside the box around the damage but outside each of its
/// rectangles is not painted: the painter's clip is the rectangles, so its
/// body could change no pixel. With the walk uncut, it paints.
#[test]
fn damage_engaged_multirect_skips_a_clean_leaf_between_the_rectangles() {
    on_main(|| {
        let engaged = drive_frame(WINDOW, corner_leaves(), &[0, 1], true);
        assert_eq!(engaged.dirty_leaf_count, 2);
        assert!(
            engaged
                .recorder
                .damage_clips
                .iter()
                .any(|call| call.len() > 1),
            "fixture: the frame is cut to more than one rectangle, got {:?}",
            engaged.recorder.damage_clips
        );
        assert!(engaged.recorder.tag_present(TAG_A) && engaged.recorder.tag_present(TAG_B));
        assert!(
            !engaged.recorder.tag_present(TAG_CLEAN_NEAR),
            "a clean leaf that no damage rectangle reaches was painted"
        );
        let uncut = drive_frame(WINDOW, corner_leaves(), &[0, 1], false);
        assert!(
            uncut.recorder.tag_present(TAG_CLEAN_NEAR),
            "control: without the cut every leaf paints"
        );
    });
}

/// Counts the times the paint walk reaches it (the over-children hook runs
/// for every node the walk reaches, painted or not).
struct WalkProbe {
    reached: std::rc::Rc<std::cell::Cell<u32>>,
}
impl Renderable for WalkProbe {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for WalkProbe {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 20.0,
            height: 20.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
    fn type_name(&self) -> &'static str {
        "WalkProbe"
    }
    fn paint_over_children(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        self.reached.set(self.reached.get() + 1);
    }
}

/// A frame whose damage is one leaf does not walk a group of widgets that
/// paints nowhere near it; a frame that is not cut walks everything.
#[test]
#[allow(unsafe_code)]
fn damage_engaged_walk_leaves_a_subtree_outside_the_damage_alone() {
    on_main(|| {
        let _env_guard = ENV_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let saved = std::env::var(ENV_FLAG).ok();
        let scope = SignalScope::new();
        scope.run(|| {
            let local = |x: f32, y: f32, w: f32, h: f32| {
                openapp_geo::space::Rect::<openapp_geo::space::Local>::new(x, y, w, h)
            };
            let reached = std::rc::Rc::new(std::cell::Cell::new(0u32));
            let probes: Vec<(Box<dyn Widget>, _)> = (0..6)
                .map(|i| {
                    (
                        Box::new(WalkProbe {
                            reached: std::rc::Rc::clone(&reached),
                        }) as Box<dyn Widget>,
                        local(10.0 + 30.0 * i as f32, 10.0, 20.0, 20.0),
                    )
                })
                .collect();
            let signal = Signal::new(0u32);
            let leaf = GridLeaf {
                signal: signal.clone(),
                tag: TAG_A,
                size: Size {
                    width: 40.0,
                    height: 40.0,
                },
            };
            let root = GridRoot::new(vec![
                (
                    Box::new(leaf) as Box<dyn Widget>,
                    local(0.0, 0.0, 40.0, 40.0),
                ),
                (
                    Box::new(GridRoot::new(probes)) as Box<dyn Widget>,
                    local(600.0, 600.0, 300.0, 100.0),
                ),
            ]);
            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(78).unwrap()));
            let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
            runtime.set_root(root_id);
            runtime.layout(WINDOW);
            unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
            runtime.paint(&mut MockPainter::new());
            assert_eq!(
                reached.get(),
                6,
                "fixture: the first frame walks every probe"
            );

            signal.set(1);
            let _ = runtime.flush_signals();
            let mut recorder = MockPainter::new();
            runtime.paint(&mut recorder);
            assert!(recorder.tag_present(TAG_A), "the dirty leaf repaints");
            assert_eq!(
                reached.get(),
                6,
                "the walk reached probes 600 pixels away from the only damage"
            );

            unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "0") };
            signal.set(2);
            let _ = runtime.flush_signals();
            runtime.paint(&mut MockPainter::new());
            assert_eq!(
                reached.get(),
                12,
                "control: an uncut frame walks every probe"
            );
        });
        match saved {
            Some(v) => unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, v) },
            None => unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) },
        }
    });
}
