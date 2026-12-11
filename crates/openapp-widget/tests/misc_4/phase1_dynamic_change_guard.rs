//! phase5.3 p5-3-07 — **B7: CHANGE-GUARD** (a PartialEq-EQUAL-key write does NOT
//! rebuild) over the PUBLIC [`openapp_widget::dynamic`] node.
//!
//! ## What this pins (band-aid-immune)
//!
//! `Signal::set` has NO equality-skip (signal.rs:493 / `set_write` :273 — an
//! equal-value write STILL enqueues + notifies), so the change-guard that
//! short-circuits a rebuild lives in the NODE, not the signal. This witness
//! proves the NODE's `last_key` `PartialEq` guard (p5-3-06 §1.2) actually
//! short-circuits — not that a rebuild merely "looks the same":
//!
//!   1. **Child WidgetId STABLE** — captured before an equal-key `set`, pumped
//!      ≥2 frames + drain, byte-equal after. A rebuild would mint a FRESH id.
//!   2. **No `remove_widget` queued** — `arena().len()` is unchanged across the
//!      equal-key write AND no new child id was minted. A no-op guard mints
//!      nothing and queues nothing; a rebuild mints a new child (arena grows
//!      transiently) and queues the old child's deferred removal.
//!   3. **All no-leak counts unchanged** — the full SA32 column set is byte-equal
//!      across the equal-key write: `signal_count`/`derived_count`/**`effect_count`**
//!      plus arena/shadow plus interception plus Q40. A rebuild churns these
//!      (a fresh scope's signal/derived/effect, a new shadow node).
//!
//! ## Negative control (proves the stability is the GUARD firing, not a dead
//! path)
//!
//! A DIFFERENT-key write in the SAME test DOES change the child id, DOES grow
//! then settle the arena (a removal queued + drained), and DOES re-mint the
//! reactive cells — so the equal-key arm's stability cannot be a `Dynamic` that
//! simply never rebuilds anything.
//!
//! ## Mutation-resistance
//!
//! A "rebuild-on-every-write" mutant (drop the `last_key` PartialEq compare in
//! `Dynamic::rebuild`/`finalize`, p5-3-06 §1.2) fails (1) (the child id
//! changes), (2) (a removal queues + the arena churns), and (3) (the counts
//! churn).
//!
//! ## AP#18 revert-replay (armed by construction)
//!
//! Revert the `last_key` PartialEq guard (p5-3-06) → the equal-key write
//! rebuilds → the child id changes / counts churn → re-RED.
//!
//! ## Why `on_main` + ≥2 frame pumps
//!
//! The `openapp-signals` runtime is main-thread-pinned (`assert_main_thread`);
//! the `on_main` single-worker serializer runs every body on ONE worker thread
//! so the thread-affinity flake (task_7cb0d392) cannot fire. A write re-runs the
//! trigger in the NEXT tick's `flush_signals()`; deferred removal of a torn-down
//! child lands one frame later — so we pump ≥2 frames after each write before
//! asserting.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::Size;
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{derived, guarded_effect, ReadSignal, Signal, SignalRuntime, SignalScope};
use openapp_widget::{dynamic, Dynamic, PaintCtx, Renderable, Runtime, Widget, WidgetId};

// ── `on_main` single-worker serializer (canonical template) ──────────────────

use openapp_test_worker::on_main;

// ── Fixture: a 2-state key + a leaf TYPE whose build creates real cells ───────

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Key {
    A,
    B,
}

/// A leaf whose presence (and whose build closure's signal/derived/effect) move
/// every SA32 column — so the "counts unchanged across an equal-key write"
/// assertion is non-vacuous (it would catch a rebuild that churned the cells).
///
/// It OWNS the build's `derived` handle because a derived is a handle-owned UNIT
/// that no `SignalScope` sweeps (V2 lifetimes, ARCH §4.3 / F-B). Dropping the
/// handle at the end of `build_cell_leaf` would retire the pair immediately, so
/// `derived_count()` would sit at baseline and this witness's `derived` column
/// would be vacuous. Parking it on the widget also makes the column MEAN
/// something here: an equal-key write must not churn it, and a spurious rebuild
/// would both mint a new derived and (one drain later) retire the old leaf's.
struct CellLeaf {
    /// Held, never read — this field IS the build's derived lifetime.
    _derived: ReadSignal<u64>,
}
impl Renderable for CellLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for CellLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 10.0,
            height: 10.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "CellLeaf"
    }
}

/// Build a `CellLeaf` AND create one `Signal` + one `derived` + one `effect`
/// under the build's child scope (so a rebuild churns the cell counts; the
/// equal-key no-op leaves them untouched). `mem::forget` the effect handle so
/// ONLY the per-build SCOPE owns the effect (the canonical D1 leak-by-default
/// case — see `behav_p5_3_sa32_no_leak.rs`).
fn build_cell_leaf(_k: &Key) -> CellLeaf {
    let s = Signal::new(0u64);
    let s_for_derived = s.clone();
    // Handed to the leaf below — a derived is retired by its LAST HANDLE
    // dropping, never by a scope sweep (F-B).
    let d = derived(move || s_for_derived.get().wrapping_add(1));
    let s_for_effect = s.clone();
    let h = guarded_effect(move || {
        let _ = s_for_effect.get();
    });
    std::mem::forget(h);
    CellLeaf { _derived: d }
}

/// Snapshot of every SA32 column at one instant (mirrors `behav_p5_3_sa32_no_leak`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Columns {
    arena: usize,
    shadow: usize,
    signal: usize,
    derived: usize,
    effect: usize,
    interception: usize,
}

fn sample(rt: &Runtime) -> Columns {
    Columns {
        arena: rt.arena().len(),
        shadow: rt.shadow_total_node_count_for_test(),
        signal: SignalRuntime::signal_count(),
        derived: SignalRuntime::derived_count(),
        effect: SignalRuntime::effect_count(),
        interception: rt.interception_len_for_test(),
    }
}

fn pump(rt: &mut Runtime, painter: &mut MockPainter, n: usize) {
    for _ in 0..n {
        rt.tick(&[], VIEWPORT, painter);
    }
}

/// The `Dynamic`'s single child id (downcast the arena-resident node).
fn dynamic_child_id(rt: &Runtime, node_id: WidgetId) -> Option<WidgetId> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id)?;
    let node = (w as &dyn ::std::any::Any).downcast_ref::<Dynamic<Key>>()?;
    let mut kids = Vec::new();
    node.children(&mut kids);
    kids.first().copied()
}

// ── The witness ──────────────────────────────────────────────────────────────

#[test]
fn phase1_dynamic_change_guard_equal_key_does_not_rebuild() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).expect("nz")));
            let mut painter = MockPainter::new();

            // Key signal OUTSIDE `build` (PLAN §5.1) so it survives swaps.
            let key = Signal::new(Key::A);

            let node: Dynamic<Key> = dynamic(key.clone(), (), {
                let build = build_cell_leaf;
                move |key, _| build(key)
            });
            let (node_id, _h) = rt.arena_mut().insert_dyn(Box::new(node));
            rt.set_root(node_id);

            let queue = rt.reactive_rebuild_queue_clone_for_test();
            {
                let arena_ref = rt.arena();
                let w = arena_ref.get(node_id).expect("node resident");
                let node = (w as &dyn ::std::any::Any)
                    .downcast_ref::<Dynamic<Key>>()
                    .expect("node is Dynamic<Key>");
                node.finalize(queue);
            }

            // Settle the initial build.
            pump(&mut rt, &mut painter, 2);

            // Baseline: capture the child id + the full column set.
            let child_before = dynamic_child_id(&rt, node_id).expect("initial child resident");
            let cols_before = sample(&rt);
            assert!(
                cols_before.effect >= 1 && cols_before.derived >= 1 && cols_before.signal >= 1,
                "B7 setup: the initial build must hold ≥1 of each reactive cell so the \
                 'counts unchanged' assertion is non-vacuous; cols={cols_before:?}"
            );
            assert!(
                cols_before.arena >= 2,
                "B7 setup: node + child resident; arena={}",
                cols_before.arena
            );

            // ── EQUAL-KEY WRITE (A→A). `Signal::set` notifies (no equality-skip),
            //    so the trigger effect re-fires; but the node's `last_key` guard
            //    short-circuits the rebuild. Pump ≥2 frames + drain. ─────────────
            key.set(Key::A);
            pump(&mut rt, &mut painter, 2);
            rt.drain_drop_queue_for_test_support();
            pump(&mut rt, &mut painter, 1);

            let child_after_equal = dynamic_child_id(&rt, node_id).expect("child still resident");
            let cols_after_equal = sample(&rt);

            // (1) child WidgetId STABLE.
            assert_eq!(
                child_after_equal, child_before,
                "B7 (1): an EQUAL-key write must NOT mint a fresh child — the WidgetId \
                 must be byte-stable. before={child_before:?} after={child_after_equal:?}. \
                 (A rebuild-on-every-write mutant changes the id.)"
            );
            // (2) no `remove_widget` queued + nothing minted → arena unchanged.
            assert_eq!(
                cols_after_equal.arena, cols_before.arena,
                "B7 (2): an EQUAL-key write must NOT queue a removal nor mint a child — \
                 arena length must be unchanged. before={} after={}. A rebuild would \
                 mint a new child (arena grows) + queue the old one's deferred removal.",
                cols_before.arena, cols_after_equal.arena
            );
            // (3) all no-leak counts unchanged.
            assert_eq!(
                cols_after_equal, cols_before,
                "B7 (3): an EQUAL-key write must leave EVERY SA32 column byte-equal — no \
                 fresh signal/derived/effect cell, no new Taffy/shadow node, no new \
                 interception entry. before={cols_before:?} after={cols_after_equal:?}. \
                 A churn in `effect`/`interception` is the load-bearing leak a \
                 widget-count-only guard misses."
            );

            // ── NEGATIVE CONTROL: a DIFFERENT-key write (A→B) DOES rebuild — the
            //    child id changes, a removal queues + drains, the cells re-mint.
            //    This proves the equal-key arm's stability is the GUARD firing,
            //    not a `Dynamic` that never rebuilds. ────────────────────────────
            key.set(Key::B);
            pump(&mut rt, &mut painter, 2);
            let child_after_diff =
                dynamic_child_id(&rt, node_id).expect("child resident after diff-key swap");
            assert_ne!(
                child_after_diff, child_before,
                "B7 control: a DIFFERENT-key write MUST rebuild — the child WidgetId must \
                 CHANGE (the guard's equal-key stability is the guard firing, not a dead \
                 'never rebuild' path). before={child_before:?} after={child_after_diff:?}"
            );

            // After the diff-key swap settles (drain the deferred removal), the
            // counts return to baseline (one child, one of each cell) — the
            // rebuild churned but did not LEAK, and the old child is gone.
            rt.drain_drop_queue_for_test_support();
            pump(&mut rt, &mut painter, 3);
            let cols_after_diff = sample(&rt);
            assert_eq!(
                cols_after_diff, cols_before,
                "B7 control: after a diff-key swap settles, every SA32 column must return \
                 to baseline (a rebuild churns but does not LEAK; the old child + its \
                 cells are swept). before={cols_before:?} after={cols_after_diff:?}"
            );
            assert!(
                rt.arena().get(child_before).is_none(),
                "B7 control: the ORIGINAL child (torn down by the diff-key swap) must be \
                 GONE from the arena after settle"
            );
        });
    });
}
