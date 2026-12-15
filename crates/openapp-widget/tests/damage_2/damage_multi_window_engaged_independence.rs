//! Damage-pipeline hardening — HOLE #8: ENGAGED multi-window damage
//! INDEPENDENCE.
//!
//! ════════════════════════════════════════════════════════════════════
//! Why this file exists
//! ════════════════════════════════════════════════════════════════════
//!
//! Each [`openapp_widget::Runtime`] owns its OWN arena, its own
//! `bounds`, and its own `bounds_prev`. `compute_damage_set`
//! (`crates/openapp-widget/src/runtime.rs`) walks ONLY `self.arena`'s
//! dirty bits and `self.bounds` / `self.bounds_prev` — so dirtying a
//! widget in window A must produce damage in A's frame ONLY; window B's
//! `compute_damage_set` must return an EMPTY set (no dirty widget, no
//! removed widget) → no `clip_to_damage_rects`, no `skip_self` (B's
//! `damage_rect` resolves to `None`).
//!
//! Existing coverage:
//!   - `dirty_per_window_sets_are_independent.rs` proves per-window
//!     DIRTY-BIT isolation, but never engages the partial-repaint flag,
//!     never computes a DamageSet, and never observes the clip/paint
//!     output. It asserts on `dirty_bits_for` plumbing, not behavior.
//!   - The engaged-flag files (`damage_engaged_multirect_bounded.rs`,
//!     the §7.5 seam) drive a SINGLE runtime — they can't witness a
//!     `bounds_prev` / damage leak ACROSS windows.
//!
//! This file closes the gap: two independent runtimes under the engaged
//! flag, dirty a leaf in window A only, drive BOTH paints with recording
//! painters, and assert on OBSERVABLE behavior:
//!   (A) A's frame clips to A's dirty region (one `clip_to_damage_rects`
//!       call covering A's dirty leaf) and SKIPS A's far clean leaf.
//!   (B) B's frame produces NO `clip_to_damage_rects` at all (empty
//!       damage set) and — because nothing was dirtied, nothing leaked
//!       from A, and B's frame fingerprint is unchanged since its
//!       warm-up — takes the STEADY-IDLE SKIP (ARCH §15.3
//!       `paint::idle_skip`): NO leaf paints at all; the persistent
//!       surface already holds B's pixels. B's `bounds_prev` / damage
//!       is untouched by A's write. (Pre-idle-skip this arm asserted
//!       the whole-tree fallback — every B leaf painting; the skip
//!       SHARPENS the leak oracle: a cross-window leak gives B a
//!       NON-empty damage set, which voids the skip and produces a
//!       clip call + partial fills — both caught below.)
//!
//! ════════════════════════════════════════════════════════════════════
//! Mutation-resistance
//! ════════════════════════════════════════════════════════════════════
//!
//! If a regression made `compute_damage_set` consult a process-global
//! dirty source (instead of `self.arena`), or made `bounds_prev` shared
//! across runtimes, window B would compute a non-empty damage set on A's
//! write → the steady-idle skip would NOT fire → B's recorder would log
//! a `clip_to_damage_rects` call and partial fills → assertion (B) RED
//! on both counts. The negative companion (drive B with NOTHING dirty
//! in EITHER window under the flag) pins the baseline: B's
//! no-clip/no-fill idle-skip outcome is the same whether or not A was
//! dirtied — the only way A's state could change B's frame is a
//! cross-window leak.
//!
//! ════════════════════════════════════════════════════════════════════
//! Harness
//! ════════════════════════════════════════════════════════════════════
//!
//! Same env-Mutex + singleton-worker `on_main` + local recording
//! `MockPainter` pattern as `damage_engaged_multirect_bounded.rs`. Both
//! runtimes live in ONE `SignalScope` and are driven under ONE held
//! `ENV_LOCK` critical section so the process-global flag covers both
//! paints atomically.

#![deny(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{
    PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};

// ── env critical-section lock ─────────────────────────────────────────
static ENV_LOCK: Mutex<()> = Mutex::new(());
const ENV_FLAG: &str = "OPENAPP_DAMAGE_RECT_PARTIAL_REPAINT";

// ── Singleton worker (thread-affinity routing) ────────────────────────

use openapp_test_worker::on_main;

// ── Local recording painter ───────────────────────────────────────────

use openapp_paint::test_support::mock::MockPainter;
/// The read helpers over MockPainter's damage-clip side channels (U5-13).
trait ClipReads {
    fn all_clip_rects(&self) -> Vec<Rect>;
    fn tag_count(&self, tag: Color) -> usize;
    fn tag_present(&self, tag: Color) -> bool;
}
impl ClipReads for MockPainter {
    fn all_clip_rects(&self) -> Vec<Rect> {
        self.damage_clips.iter().flatten().copied().collect()
    }

    fn tag_count(&self, tag: Color) -> usize {
        self.fill_rect_colors()
            .iter()
            .filter(|c| **c == tag)
            .count()
    }

    fn tag_present(&self, tag: Color) -> bool {
        self.tag_count(tag) > 0
    }
}
// ── Fixture widgets (same shape as the §-multirect file) ──────────────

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

// ── Window builder ────────────────────────────────────────────────────

struct LeafSpec {
    rect: openapp_geo::space::Rect<openapp_geo::space::Local>,
    tag: Color,
}

/// A built window: its runtime, the per-leaf signals (so the caller can
/// dirty a specific leaf), the resolved leaf ids, and the warm-up done.
struct BuiltWindow {
    runtime: Runtime,
    signals: Vec<Signal<u32>>,
    leaf_ids: Vec<WidgetId>,
}

/// Build a window, run a warm-up layout+paint (flag OFF) so the PaintOnly
/// edges register and the dirty bits clear. Leaves nothing dirty.
#[allow(unsafe_code)]
fn build_window(window_raw: u64, window: Size, leaves: &[LeafSpec]) -> BuiltWindow {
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
    let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(window_raw).unwrap()));
    let (root_id, _h) = runtime.arena_mut().insert_dyn(Box::new(root));
    runtime.set_root(root_id);

    runtime.layout(window);
    {
        // Warm-up at the pristine default env. (Opt-out semantics:
        // unset = ENGAGED — but the warm-up tree is fresh-insert
        // all-dirty, so the damage set is in full-repaint state and the
        // whole tree paints either way, arming the idle-skip
        // fingerprint.)
        // SAFETY: nextest process-per-test; no concurrent env readers
        unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) };
        let mut warmup = MockPainter::new();
        runtime.paint(&mut warmup);
    }

    let mut leaf_ids: Vec<WidgetId> = Vec::new();
    runtime
        .arena()
        .get(root_id)
        .expect("root present")
        .children(&mut leaf_ids);
    assert_eq!(
        leaf_ids.len(),
        leaves.len(),
        "fixture: window {window_raw} must register exactly {} children",
        leaves.len()
    );

    BuiltWindow {
        runtime,
        signals,
        leaf_ids,
    }
}

/// Count paint-dirty leaves in a built window (the same per-leaf walk
/// `compute_damage_set` does).
fn dirty_leaf_count(w: &BuiltWindow) -> usize {
    w.leaf_ids
        .iter()
        .filter(|id| {
            w.runtime
                .arena()
                .dirty_bits_for(**id)
                .expect("leaf must have a sidecar entry")
                .paint_dirty()
        })
        .count()
}

/// Paint a built window through a fresh recorder. Caller must already
/// hold ENV_LOCK and have set the flag as desired.
fn observe_paint(w: &mut BuiltWindow) -> MockPainter {
    let mut rec = MockPainter::new();
    w.runtime.paint(&mut rec);
    rec
}

// ── Tag palettes (A and B use disjoint colors so a cross-window leak in
//    the recorder would be unambiguous) ─────────────────────────────────

const A_DIRTY: Color = Color::rgba(0xA0, 0x00, 0x00, 0xFF);
const A_CLEAN_FAR: Color = Color::rgba(0xA0, 0xA0, 0x00, 0xFF);

const B_LEAF_0: Color = Color::rgba(0x00, 0x00, 0xB0, 0xFF);
const B_LEAF_1: Color = Color::rgba(0x00, 0xB0, 0xB0, 0xFF);

const WINDOW: Size = Size {
    width: 1000.0,
    height: 1000.0,
};

/// Window A: a dirty leaf (top-left) + a far clean leaf. Dirtying leaf 0
/// gives a damage bbox of (10,10,20,20) — far from the clean leaf at
/// (500,500), so under the flag A's clean leaf is SKIPPED.
fn window_a_leaves() -> Vec<LeafSpec> {
    vec![
        LeafSpec {
            rect: openapp_geo::space::Rect::new(10.0, 10.0, 20.0, 20.0),
            tag: A_DIRTY,
        },
        LeafSpec {
            rect: openapp_geo::space::Rect::new(500.0, 500.0, 20.0, 20.0),
            tag: A_CLEAN_FAR,
        },
    ]
}

/// Window B: two leaves, placed at the SAME coordinates as A's leaves so
/// that IF A's damage leaked into B, B's leaf at (10,10) would be clipped
/// and B's leaf at (500,500) would be skipped — i.e. a leak would be
/// directly visible as B's far leaf going missing.
fn window_b_leaves() -> Vec<LeafSpec> {
    vec![
        LeafSpec {
            rect: openapp_geo::space::Rect::new(10.0, 10.0, 20.0, 20.0),
            tag: B_LEAF_0,
        },
        LeafSpec {
            rect: openapp_geo::space::Rect::new(500.0, 500.0, 20.0, 20.0),
            tag: B_LEAF_1,
        },
    ]
}

// A's dirty leaf index.
const A_DIRTY_IDX: usize = 0;

// ════════════════════════════════════════════════════════════════════
// Test: dirty A only, both under the flag → A clips/skips, B is untouched
// (empty damage, no clip, all B leaves paint).
// ════════════════════════════════════════════════════════════════════

#[test]
#[allow(unsafe_code)]
fn engaged_dirty_in_window_a_does_not_damage_window_b() {
    on_main(|| {
        let _env_guard = ENV_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let scope = SignalScope::new();
        let (rec_a, rec_b, a_dirty_bounds, a_far_bounds) = scope.run(|| {
            let mut win_a = build_window(81, WINDOW, &window_a_leaves());
            let mut win_b = build_window(82, WINDOW, &window_b_leaves());

            let a_dirty_bounds = win_a
                .runtime
                .bounds_for_test_support()
                .get(win_a.leaf_ids[0])
                .expect("A leaf 0 bounded");
            let a_far_bounds = win_a
                .runtime
                .bounds_for_test_support()
                .get(win_a.leaf_ids[1])
                .expect("A leaf 1 bounded");

            // ── Dirty leaf 0 in WINDOW A ONLY. ──
            win_a.signals[A_DIRTY_IDX].set(1);
            // Flush each runtime's own pending dirty into its arena. The
            // pending queue is process-global, so we flush A first, then
            // B — B's flush no-ops because A's leaf id is not in B's arena
            // (the per-window isolation contract).
            let _ = win_a.runtime.flush_signals();
            let _ = win_b.runtime.flush_signals();

            // Fixture invariants: A has exactly one dirty leaf; B has NONE
            // (no cross-window dirty leak at the bit level — the
            // precondition for the damage-level independence we assert
            // below).
            assert_eq!(
                dirty_leaf_count(&win_a),
                1,
                "fixture: window A must have exactly ONE paint-dirty leaf"
            );
            assert_eq!(
                dirty_leaf_count(&win_b),
                0,
                "fixture: window B must have ZERO paint-dirty leaves after \
                 A's signal write — a non-zero count is a cross-window dirty \
                 leak (precondition for the damage independence under test)"
            );

            // ── Observe BOTH paints under the flag. ──
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
            let rec_a = observe_paint(&mut win_a);
            let rec_b = observe_paint(&mut win_b);
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) };

            (rec_a, rec_b, a_dirty_bounds, a_far_bounds)
        });

        // ── (A) Window A clips to its dirty region and skips its far
        //        clean leaf. ──
        assert_eq!(
            rec_a.damage_clips.len(),
            1,
            "(A) window A must call clip_to_damage_rects exactly once — saw \
             {} calls: {:?}",
            rec_a.damage_clips.len(),
            rec_a.damage_clips
        );
        assert!(
            rec_a.all_clip_rects().iter().any(|r| r.origin.x
                < a_dirty_bounds.origin.x + a_dirty_bounds.size.width
                && r.origin.x + r.size.width > a_dirty_bounds.origin.x
                && r.origin.y < a_dirty_bounds.origin.y + a_dirty_bounds.size.height
                && r.origin.y + r.size.height > a_dirty_bounds.origin.y),
            "(A) A's damage clip must cover A's dirty leaf {a_dirty_bounds:?}; \
             clip rects = {:?}",
            rec_a.all_clip_rects()
        );
        assert!(
            rec_a.tag_count(A_DIRTY) == 1,
            "(A) A's dirty leaf must paint exactly once — fills = {:?}",
            rec_a.fill_rect_colors()
        );
        assert!(
            !rec_a.tag_present(A_CLEAN_FAR),
            "(A) A's far clean leaf at {a_far_bounds:?} must be SKIPPED under \
             the flag — tag {A_CLEAN_FAR:?} present. fills = {:?}",
            rec_a.fill_rect_colors()
        );

        // ── (B) Window B is UNTOUCHED by A's write. ──
        // B's compute_damage_set sees no dirty/removed widget → empty set
        // → damage_rect == None → NO clip and NO skip. A leak (shared
        // bounds_prev / global dirty source) would make B clip to A's
        // region and skip B's far leaf.
        assert!(
            rec_b.damage_clips.is_empty(),
            "(B) window B must produce an EMPTY damage set → NO \
             clip_to_damage_rects, even with the flag ON, because nothing \
             in B is dirty and A's damage must NOT leak across runtimes. \
             Saw clip calls: {:?}. (A shared-bounds_prev or global-dirty \
             regression makes this non-empty.)",
            rec_b.damage_clips
        );
        // Empty damage + unchanged fingerprint ⇒ STEADY-IDLE SKIP: B
        // paints NOTHING (the persistent surface already holds B's
        // warm-up pixels). A cross-window leak gives B a non-empty
        // damage set, voiding the skip — partial fills would appear
        // here (and the clip assertion above trips alongside).
        assert!(
            rec_b.fill_rect_colors().is_empty(),
            "(B) untouched window B must steady-idle-skip — NO fills at \
             all. Partial fills mean A's write leaked into B's damage \
             set (which voids the skip). fills = {:?}",
            rec_b.fill_rect_colors()
        );
    });
}

// ════════════════════════════════════════════════════════════════════
// Baseline: NOTHING dirty in either window, both under the flag. B's
// outcome here (no clip, both leaves paint) is IDENTICAL to B's outcome
// in the test above — proving A's write did not change B's frame.
// ════════════════════════════════════════════════════════════════════

#[test]
#[allow(unsafe_code)]
fn engaged_clean_window_b_baseline_matches_independence_case() {
    on_main(|| {
        let _env_guard = ENV_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let scope = SignalScope::new();
        let rec_b = scope.run(|| {
            // Build A too (and leave it clean) so the only difference from
            // the test above is whether A's signal was written.
            let _win_a = build_window(91, WINDOW, &window_a_leaves());
            let mut win_b = build_window(92, WINDOW, &window_b_leaves());

            // Nothing dirtied in EITHER window.
            let _ = win_b.runtime.flush_signals();
            assert_eq!(
                dirty_leaf_count(&win_b),
                0,
                "baseline: window B must have zero dirty leaves"
            );

            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::set_test_env(ENV_FLAG, "1") };
            let rec_b = observe_paint(&mut win_b);
            // SAFETY: nextest process-per-test; no concurrent env readers
            unsafe { openapp_trace::test_env::remove_test_env(ENV_FLAG) };
            rec_b
        });

        // Same as the independence case: empty damage ⇒ no clip, both
        // leaves paint. If these differed from the independence case, A's
        // write WOULD be influencing B — which is exactly the leak the
        // independence test rules out.
        assert!(
            rec_b.damage_clips.is_empty(),
            "baseline: clean window B must produce NO clip_to_damage_rects — \
             saw {:?}",
            rec_b.damage_clips
        );
        assert!(
            rec_b.fill_rect_colors().is_empty(),
            "baseline: clean window B steady-idle-skips (no fills) — \
             IDENTICAL to the independence case's B outcome, proving A's \
             write did not change B's frame. fills = {:?}",
            rec_b.fill_rect_colors()
        );
    });
}
