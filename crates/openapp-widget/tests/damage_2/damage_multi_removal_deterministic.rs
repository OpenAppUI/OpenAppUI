//! **Council hole #3 — multi-removal `DamageSet` partition determinism.**
//!
//! Pins the ProdFix in `crates/openapp-widget/src/runtime.rs`
//! `Runtime::compute_damage_set` (the `contributions.sort_by(...)` step,
//! ~runtime.rs:2548-2558): the contributing rects are gathered from two
//! `std::HashMap` walks (`id_to_slot` for live-dirty widgets, `bounds_prev`
//! for REMOVED widgets) whose iteration order is randomized per run, then
//! **sorted by rect geometry** (`f32::total_cmp` on `(x, y, w, h)`) BEFORE
//! being fed to the order-sensitive [`openapp_paint::DamageSet::add`].
//!
//! `DamageSet::add` is order-sensitive ONLY beyond the capacity-8 eviction
//! boundary (`damage.rs` Limit 2: the smallest-growth-ratio merge that
//! picks which pair to coalesce depends on the sequence of `add` calls).
//! Below 8 simultaneous contributions the union is order-invariant; beyond
//! 8 the resulting clip *partition* diverges run-to-run with the HashMap
//! seed. The ProdFix's sort fixes the tie-break ordering, so the partition
//! becomes reproducible while the order-invariant bounding union is
//! unchanged.
//!
//! # Why this is a determinism test, not a coverage test
//!
//! We remove TWELVE widgets in a single frame (> the capacity-8 eviction
//! boundary), each at a DISTINCT disjoint rect, then drive `Runtime::paint`
//! with the env-gated partial-repaint flag ON. The removed widgets'
//! `bounds_prev` rects survive one frame (the documented one-frame survival,
//! `dirty.rs` / `runtime.rs:2526-2547`) and are the SOLE contributors to the
//! `DamageSet` this frame (no live widget is paint-dirty). The engaged paint
//! path collects `set.rects()` and hands them to
//! [`openapp_paint::Painter::clip_to_damage_rects`]
//! (`runtime.rs:5800-5806`) — so a recording [`MockPainter`] painter
//! captures the EXACT post-eviction partition the production canvas would be
//! clipped to.
//!
//! Because `compute_damage_set` is private, we observe the partition through
//! the recording-painter seam (the same band-aid-immune observer the P4.10.19
//! engaged-coverage seam uses — `MockPainter`'s `damage_clips` channel).
//!
//! # The deterministic partition (computed off the documented `DamageSet`
//!   heuristic, verified against the live runtime below)
//!
//! 12 strip rects at `x = 10 + 40*i, y = 10, 20×20` for `i in 0..12`, in a
//! 600×600 window. Sorted by `x` ascending, fed to `add`: the first 8 fill
//! capacity; the 9th..12th each trigger the smallest-growth-ratio eviction,
//! which repeatedly coalesces the LEFTMOST adjacent pair (lowest growth
//! ratio). The fixed result is 8 rects:
//!
//! ```text
//!   (10,  10, 180, 20)   ← the 5 leftmost strip-rects merged (x=10..190)
//!   (210, 10,  20, 20)
//!   (250, 10,  20, 20)
//!   (290, 10,  20, 20)
//!   (330, 10,  20, 20)
//!   (370, 10,  20, 20)
//!   (410, 10,  20, 20)
//!   (450, 10,  20, 20)
//! ```
//!
//! The bounding union is `(10, 10, 460, 20)` and is order-INVARIANT (it is
//! unchanged whatever the insertion order). The *partition* above is fixed
//! ONLY because of the sort: without it, a different HashMap iteration order
//! lands the merged 180-wide rect at a different x (verified by a standalone
//! permutation simulation against the same `DamageSet` heuristic — e.g. one
//! permutation yields `(90,10,180,20)` with the same bounding union). This
//! test asserts the SORTED partition, run repeatedly in-process to show
//! stability.
//!
//! # env is process-global → single-thread harness + file-local Mutex
//!
//! `OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT` is read via `std::env::var` at paint
//! time (process-global). Every test body funnels through ONE singleton
//! worker thread (the signal runtime is `!Send` + main-thread-asserted) AND
//! holds a file-local `Mutex` across the whole set→paint→unset critical
//! section so a sibling test in this binary cannot flip the flag under our
//! feet. Mirrors `seam_p4_10_19_partial-repaint-engaged-coverage.rs`.

#![deny(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_paint::test_support::mock::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::Dimension;
use openapp_widget::{
    LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};

// ── Singleton main-thread worker (signal runtime is `!Send`) ──────────

use openapp_test_worker::on_main;

const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

/// File-local lock held across the WHOLE set→paint→unset critical section.
/// The process-global `ENV_FLAG` is read at paint time, so without this a
/// sibling test could `remove_var` between this fn's `set_var` and its
/// observed paint. `.unwrap_or_else(PoisonError::into_inner)` tolerates a
/// sibling panicking while holding the guard.
fn engaged_env_lock() -> &'static Mutex<()> {
    static ENGAGED_ENV_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    ENGAGED_ENV_LOCK.get_or_init(|| Mutex::new(()))
}

const VIEWPORT: Size = Size {
    width: 600.0,
    height: 600.0,
};

// Number of widgets removed in one frame. MUST exceed CAPACITY (= 8) so the
// smallest-growth-ratio eviction (the order-sensitive merge the sort fixes)
// runs. 12 > 8.
const N_REMOVED: usize = 12;

/// The fixed, deterministic post-eviction partition for the 12 strip rects,
/// in canonical (x ascending) order. See the module docs for the derivation.
fn expected_partition() -> Vec<Rect> {
    vec![
        openapp_geo::space::Rect::new(10.0, 10.0, 180.0, 20.0), // 5 leftmost strip-rects coalesced
        openapp_geo::space::Rect::new(210.0, 10.0, 20.0, 20.0),
        openapp_geo::space::Rect::new(250.0, 10.0, 20.0, 20.0),
        openapp_geo::space::Rect::new(290.0, 10.0, 20.0, 20.0),
        openapp_geo::space::Rect::new(330.0, 10.0, 20.0, 20.0),
        openapp_geo::space::Rect::new(370.0, 10.0, 20.0, 20.0),
        openapp_geo::space::Rect::new(410.0, 10.0, 20.0, 20.0),
        openapp_geo::space::Rect::new(450.0, 10.0, 20.0, 20.0),
    ]
}

/// Order-invariant bounding union of all 12 strip rects.
const EXPECTED_BOUNDING: Rect = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(10.0, 10.0),
    size: Size {
        width: 460.0,
        height: 20.0,
    },
};

// ── Fixture widgets ───────────────────────────────────────────────────

/// A fixed-size leaf occupying a known rect. Reads no signals. Its only job
/// is to leave a known `bounds_prev` rect behind when removed.
struct FixedLeaf {
    side: f32,
}
impl Renderable for FixedLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FixedLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: self.side,
            height: self.side,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedLeaf"
    }
}

/// Root that places its children at EXPLICIT, disjoint screen rects via
/// the `structural_placement` post-solve hook (P4.15.14-a2 — the ADR
/// §(e) successor to the retired `__lay_out_children` Vec). Carries a fixed
/// Px/Px Style sized to the viewport so the root's own bounds are the
/// damage-set window basis and no ancestor cascade reaches it.
struct GridRoot {
    sizing: LayoutStyle,
    child_rects: Vec<openapp_geo::space::Rect<openapp_geo::space::Local>>,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl GridRoot {
    fn new(
        children: Vec<Box<dyn Widget>>,
        rects: Vec<openapp_geo::space::Rect<openapp_geo::space::Local>>,
    ) -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(VIEWPORT.width))
                .with_height(Dimension::Px(VIEWPORT.height)),
            child_rects: rects,
            inline: children,
            ids: Vec::new(),
        }
    }
}
impl Renderable for GridRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for GridRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "GridRoot"
    }
    fn layout_style(&self) -> LayoutStyle {
        self.sizing
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
        self.ids.reserve(drained.len());
        for child in drained {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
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
        // The SAME explicit, disjoint parent-local rects the retired
        // `__lay_out_children` override returned, re-stamped post-solve by
        // the connected structural-placement pass. The zip keeps each rect
        // paired with ITS child id; a placement whose id is no longer live
        // (post-removal) is skipped by the pass, so dead ids contribute
        // nothing — the same live-only contract the old override kept.
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .zip(self.child_rects.iter())
                .map(|(&id, &rect)| StructuralChildPlacement::new(id, rect))
                .collect(),
        ))
    }
}

/// Build a runtime with `N_REMOVED` fixed leaves on a horizontal strip at
/// `x = 10 + 40*i, y = 10, 20×20`, lay it out + paint once (registers the
/// `bounds_prev` snapshot), and return `(runtime, root_id, child_ids)`.
#[allow(unsafe_code)]
fn build_and_warm(raw: u64) -> (Runtime, WidgetId, Vec<WidgetId>) {
    let mut children: Vec<Box<dyn Widget>> = Vec::with_capacity(N_REMOVED);
    let mut rects: Vec<openapp_geo::space::Rect<openapp_geo::space::Local>> =
        Vec::with_capacity(N_REMOVED);
    for i in 0..N_REMOVED {
        children.push(Box::new(FixedLeaf { side: 20.0 }));
        rects.push(openapp_geo::space::Rect::new(
            10.0 + (i as f32) * 40.0,
            10.0,
            20.0,
            20.0,
        ));
    }

    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(raw).unwrap()));
    let root = GridRoot::new(children, rects);
    let (root_id, _) = runtime
        .arena_mut()
        .insert_dyn(Box::new(root) as Box<dyn Widget>);
    runtime.set_root(root_id);

    // Frame 1 (flag OFF): layout + paint. End-of-paint snapshot_bounds_prev
    // captures every leaf's 20×20 rect; clear_all_dirty_bits zeroes the bits.
    // SAFETY: nextest process-per-test; no concurrent env readers
    unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) };
    runtime.layout(VIEWPORT);
    {
        let mut warmup = MockPainter::new();
        runtime.paint(&mut warmup);
    }

    let mut child_ids: Vec<WidgetId> = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .unwrap()
        .children(&mut child_ids);
    (runtime, root_id, child_ids)
}

/// Run ONE full scenario: build, remove all N leaves in a single frame,
/// drive the engaged paint frame through a fresh recorder, and return the
/// recorded clip-rect partition (the `DamageSet::rects()` the canvas was
/// clipped to). The env flag is set/removed entirely inside this fn under the
/// file-local lock + on the singleton worker thread.
#[allow(unsafe_code)]
fn run_scenario(raw: u64) -> Vec<Rect> {
    let _env_guard = engaged_env_lock()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);

    let scope = SignalScope::new();
    scope.run(|| {
        let (mut runtime, _root_id, child_ids) = build_and_warm(raw);
        assert_eq!(
            child_ids.len(),
            N_REMOVED,
            "fixture: GridRoot must register exactly {N_REMOVED} children"
        );

        // Sanity: each leaf's frame-1 bounds is its placement rect, so the
        // surviving `bounds_prev` rects are the exact contributions we expect.
        for (i, &id) in child_ids.iter().enumerate() {
            let r = runtime
                .bounds_for_test_support()
                .get(id)
                .expect("each leaf must be bounded after frame 1");
            let want = openapp_geo::space::Rect::<openapp_geo::space::Committed>::new(
                10.0 + (i as f32) * 40.0,
                10.0,
                20.0,
                20.0,
            );
            assert!(
                (r.origin.x - want.origin.x).abs() < 0.5
                    && (r.origin.y - want.origin.y).abs() < 0.5
                    && (r.size.width - want.size.width).abs() < 0.5
                    && (r.size.height - want.size.height).abs() < 0.5,
                "fixture: leaf {i} bounds {r:?} must equal placement {want:?}"
            );
        }

        // ── Remove ALL N leaves in a SINGLE frame (record intent + drain).
        //    Their `bounds_prev` entries survive this one frame; the next
        //    `snapshot_bounds_prev` (end of the observed paint) drops them.
        for &id in &child_ids {
            runtime.remove_widget(id);
        }
        runtime.drain_drop_queue_for_test_support();
        for &id in &child_ids {
            assert!(
                runtime.arena().get(id).is_none(),
                "post-drain: every removed leaf must be gone from the arena"
            );
        }

        // ── Observed frame (flag ON). Do NOT re-layout: the root viewport
        //    bounds + the removed leaves' `bounds_prev` rects both persist
        //    from frame 1, and the removed-widget contribution loop reads
        //    `bounds_prev` directly. The 12 surviving rects are the SOLE
        //    contributors (no live widget is paint-dirty), so the engaged
        //    path collects the post-eviction partition into
        //    `clip_to_damage_rects`.
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
        let mut recorder = MockPainter::new();
        runtime.paint(&mut recorder);
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) };

        // The engaged path must have actually fired (else the partition was
        // never observed → a false green guard).
        assert!(
            !recorder.damage_rects().is_empty(),
            "engaged path must call clip_to_damage_rects with the flag ON; \
             recorder saw ZERO clip rects (engaged arm in runtime.rs did not fire). \
             clears={}",
            recorder.clears.len()
        );
        recorder.damage_rects()
    })
}

/// Normalize a partition to a canonical, comparable form: sort by
/// `(x, y, w, h)` and round to whole pixels (the placement geometry is
/// integral, so rounding is exact and just defends the comparison against
/// f32 noise).
fn canonical(mut rects: Vec<Rect>) -> Vec<(i64, i64, i64, i64)> {
    rects.sort_by(|a, b| {
        a.origin
            .x
            .total_cmp(&b.origin.x)
            .then(a.origin.y.total_cmp(&b.origin.y))
            .then(a.size.width.total_cmp(&b.size.width))
            .then(a.size.height.total_cmp(&b.size.height))
    });
    rects
        .into_iter()
        .map(|r| {
            (
                r.origin.x.round() as i64,
                r.origin.y.round() as i64,
                r.size.width.round() as i64,
                r.size.height.round() as i64,
            )
        })
        .collect()
}

fn bounding_of(rects: &[Rect]) -> Rect {
    let first = rects[0];
    let mut min_x = first.origin.x;
    let mut min_y = first.origin.y;
    let mut max_x = first.origin.x + first.size.width;
    let mut max_y = first.origin.y + first.size.height;
    for r in &rects[1..] {
        min_x = min_x.min(r.origin.x);
        min_y = min_y.min(r.origin.y);
        max_x = max_x.max(r.origin.x + r.size.width);
        max_y = max_y.max(r.origin.y + r.size.height);
    }
    openapp_geo::space::Rect::new(min_x, min_y, max_x - min_x, max_y - min_y)
}

// ══════════════════════════════════════════════════════════════════════
// Test 1 — the multi-removal partition is the SPECIFIC deterministic set.
// ══════════════════════════════════════════════════════════════════════
#[test]
fn multi_removal_partition_is_the_specific_deterministic_set() {
    on_main(|| {
        let got = run_scenario(0xD1);
        let expected = expected_partition();

        // Exact rect-count: at capacity (8) after evicting 12 → 8.
        assert_eq!(
            got.len(),
            expected.len(),
            "the post-eviction partition must hold exactly {} rects (capacity-8 \
             after 12 contributions); got {} rects: {:?}",
            expected.len(),
            got.len(),
            got
        );

        // Exact partition (the load-bearing determinism claim): the sorted
        // contributions produce THIS specific clip set. Without the ProdFix
        // sort, the merged 180-wide rect would land at a HashMap-seed-
        // dependent x (e.g. 90 instead of 10), so this exact-set assertion
        // would be flaky run-to-run.
        assert_eq!(
            canonical(got.clone()),
            canonical(expected.clone()),
            "the multi-removal DamageSet partition must be the SPECIFIC \
             deterministic set {:?} (derived from the contribution sort). A \
             differing partition with the same bounding union means the sort \
             was dropped and the capacity-8 eviction is back to HashMap-order \
             dependence. got={:?}",
            canonical(expected),
            canonical(got),
        );

        // The bounding union is order-INVARIANT — it must match regardless of
        // the partition. This separates "the sort changed the partition"
        // (the determinism property under test) from "the damage region
        // itself is wrong" (a different bug).
        let got_bound = bounding_of(&got);
        assert!(
            (got_bound.origin.x - EXPECTED_BOUNDING.origin.x).abs() < 0.5
                && (got_bound.origin.y - EXPECTED_BOUNDING.origin.y).abs() < 0.5
                && (got_bound.size.width - EXPECTED_BOUNDING.size.width).abs() < 0.5
                && (got_bound.size.height - EXPECTED_BOUNDING.size.height).abs() < 0.5,
            "bounding union {got_bound:?} must equal the order-invariant \
             union {EXPECTED_BOUNDING:?} of all 12 removed rects"
        );
    });
}

// ══════════════════════════════════════════════════════════════════════
// Test 2 — STABILITY: the same scenario yields the IDENTICAL partition on
// every in-process repetition. If the contribution order were still
// HashMap-seeded, repeated runs (each with a fresh Runtime → fresh HashMaps,
// re-seeded per process but consulted in the SAME insertion sequence) would
// be a weak witness; the stronger witness is that the partition equals the
// fixed `expected_partition()` EVERY time — which only the sort guarantees.
// ══════════════════════════════════════════════════════════════════════
#[test]
fn multi_removal_partition_is_stable_across_repetitions() {
    on_main(|| {
        let expected = canonical(expected_partition());
        let mut first: Option<Vec<(i64, i64, i64, i64)>> = None;
        // Distinct WindowId raw per run so each Runtime is fresh (distinct
        // arena / bounds_prev HashMaps), exercising the contribution gather
        // independently each iteration.
        for run in 0..5u64 {
            let got = canonical(run_scenario(0x100 + run));
            assert_eq!(
                got.len(),
                expected.len(),
                "run {run}: partition rect-count must be {} (got {})",
                expected.len(),
                got.len()
            );
            assert_eq!(
                got, expected,
                "run {run}: the partition must be the SAME specific deterministic \
                 set on every repetition. Divergence between runs proves the \
                 capacity-8 eviction order is unpinned (the ProdFix sort is the \
                 ONLY thing that makes it reproducible across HashMap seeds)."
            );
            match &first {
                None => first = Some(got),
                Some(f) => assert_eq!(
                    &got, f,
                    "run {run}: partition differs from the first run — non-deterministic"
                ),
            }
        }
        assert!(first.is_some(), "at least one run must have executed");
    });
}
