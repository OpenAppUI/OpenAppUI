//! SOAK — CrossFade swap must not leak the OUTGOING-SUBTREE slots across N
//! swaps (CF-LIFECYCLE bug #1 guard), and each swap's fade must actually
//! COMPLETE under the real `advance_animations` driver.
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  THE LEAK BEING SOAKED (CF-LIFECYCLE bug #1, fixed on this base by c781c8dd)
//! ════════════════════════════════════════════════════════════════════════════
//!
//! `CrossFade::rebuild` mints its two `Animated<f32>` fade tracks (outgoing
//! 1→0, incoming 0→1) via `crate::animated(...)` (`reactive.rs:1193-1196`).
//! `animated()` registers the new track with whatever animation registry is on
//! the thread-local scope stack AT MINT TIME — capturing `registry_handle =
//! None` if NO scope is installed (`animation.rs:629`).
//!
//! `rebuild` runs inside `drain_reactive_rebuilds`, called from the `tick`
//! frame. Under the BUG the rebuild drain installed NO animation scope (unlike
//! `dispatch_event`/`scope_run`), so the freshly-minted tracks orphaned
//! (`registry_handle = None`): they were NEVER added to the registry
//! `advance_animations` iterates, so the fade NEVER advanced — the OUTGOING
//! track's `elapsed` never accumulated, `is_animating()` was stuck `true`
//! FOREVER, the `paint` completion poll (`reactive.rs:950-973`) never reached
//! the `!is_animating()` branch that issues `queue_drop(outgoing_id)`, and the
//! per-swap OUTGOING subtree (its widget-arena node, Taffy node, shadow node)
//! was NEVER torn down → it leaked. (And, because `rebuild`'s change-guard
//! early-returns while `is_animating()` — `reactive.rs:1157` — a permanently
//! stuck first fade BLOCKS every subsequent swap, so the bug also wedges the
//! node: no further swap can ever take effect.)
//!
//! The FIX (c781c8dd, reinforced by the rebuild-dispatch inner scope at
//! `runtime.rs:9881-9893`) wraps the rebuild drain in
//! `crate::animation::with_animation_scope(...)` so `animated()` captures a LIVE
//! registry handle, the fade advances, `is_animating()` flips `false`, the
//! completion poll `queue_drop`s the outgoing id, and the whole outgoing subtree
//! is reclaimed — the subtree-slot columns return to baseline every swap.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//! WHAT THIS SOAK ASSERTS (the band-aid-immune contract)
//!
//! Drive N (= 60) key swaps through the REAL production `crossfade_from` →
//! `CrossFade<u64>` node, completing each fade via the REAL `advance_animations`
//! driver + draining the deferred outgoing drop between swaps, then assert:
//!
//!   GATE 1 (completion): after the soak the node is in STEADY STATE
//!     (`is_animating() == false`). Under bug #1 the very first fade sticks
//!     `is_animating() == true` forever (the orphaned tracks never tick), so
//!     this fails — the direct observable of "the fade never advanced".
//!
//!   GATE 2 (no slot leak): the per-swap OUTGOING-SUBTREE slot columns —
//!     `arena.len()` ·
//!     `shadow_total_node_count_for_test()` — return EXACTLY to the warm-up
//!     baseline (tolerance is a TIGHT, N-INDEPENDENT constant). Under bug #1 the
//!     stuck first fade leaves its outgoing subtree resident forever (arena =
//!     baseline + 1, never freed), so the equality fails. These are the columns
//!     the CF-LIFECYCLE subtree-teardown fix actually governs; under the fix
//!     they are FLAT across all N swaps.
//!
//! The `arena`/`shadow` columns are the genuine "outgoing slot leak"
//! vectors the deferred `queue_drop`→drain→`remove_widget_now` teardown frees;
//! they are bounded under the fix and leaked under the bug.
//!
//!   GATE 3 (no fade-track signal-cell leak): the `signal_count` column —
//!     each swap mints two `Animated<f32>` fade tracks, and each `Animated<f32>`
//!     owns a `Signal<f32>` (minted via `Signal::new` at `animation.rs:618`).
//!     Dropping an `Animated` only UNREGISTERS it from the animation registry
//!     (`animation.rs:537-550`); it does NOT dispose the `Signal<f32>` GRAPH
//!     CELL — signal cells are reclaimed ONLY by a `SignalScope` sweep on drop
//!     (`scope.rs:135-141`). Originally the fade tracks were minted at
//!     `reactive.rs:1193` OUTSIDE any disposable scope, so they bound to the
//!     never-disposed DEFAULT scope and accumulated EXACTLY `+2` per swap
//!     (= baseline + 2·N) — a SEPARATE leak from the CF-LIFECYCLE subtree-slot
//!     leak above. The fix mints both tracks inside a per-swap `SignalScope`
//!     stored on the node (`CrossFade::track_scope`) and replaced each swap;
//!     dropping the prior (spent) scope frees the prior swap's two cells, so
//!     `signal_count` is now FLAT across N swaps (only the current swap's two
//!     cells remain, the same at-most-one-in-flight residue present at the
//!     warm-up baseline). This soak now GATES the column to baseline + a TIGHT,
//!     N-INDEPENDENT slack; revert the fix and the +2·N growth blows past it.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//! AP#18 revert-replay (proves GATE 1+2 are a real gate, not a tautology):
//!   - Revert BOTH `with_animation_scope` wraps around the rebuild drain
//!     (`runtime.rs:9533` outer + `runtime.rs:9883` inner — they are redundant,
//!     so EITHER alone keeps registration working; both must go to re-orphan)
//!     → the tracks orphan again → the first fade sticks `is_animating()==true`
//!     → the outgoing subtree never `queue_drop`s → GATE 1 (steady state) and
//!     GATE 2 (arena returns to baseline) both go RED.
//!   - Restore the wraps → GREEN again.
//!
//! DO NOT delete / `#[ignore]` / weaken / invert. This is a falsifiable
//! acceptance gate on the production CrossFade swap lifecycle.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::time::Duration;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime, SignalScope};
use openapp_style::Dimension;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::{
    crossfade_from, CrossFade, LayoutStyle, PaintCtx, Renderable, Runtime,
    StructuralChildPlacement, StructuralPlacement, TaffyStyleContribution, Widget, WidgetArena,
};

// ── `on_main` single-worker serializer (canonical crate template) ─────────────
//
// The `openapp-signals` runtime is main-thread-pinned (`assert_main_thread`); a
// single-worker serializer runs the WHOLE soak body on ONE worker thread so the
// thread-affinity flake (task_7cb0d392) cannot fire.

use openapp_test_worker::on_main;

// ── Geometry ──────────────────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 200.0,
};

const PANEL_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(10.0, 10.0),
    size: Size {
        width: 120.0,
        height: 120.0,
    },
};

// The fade duration the production `CrossFade::rebuild` seeds (reactive.rs).
const FADE_MS: u64 = 300;

// Number of key swaps to soak. Large enough that a per-swap OUTGOING-subtree
// leak (≈ +1 arena/shadow node per swap) would be unmistakable versus the
// at-most-one in-flight-subtree bounded constant under the fix.
const SWAPS: u64 = 60;

// ── A trivial leaf the CrossFade builds per key ───────────────────────────────

const LEAF: Size = Size {
    width: 40.0,
    height: 40.0,
};

struct Leaf;
impl Renderable for Leaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Leaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(LEAF))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Leaf"
    }
}

// ── Root that places the CrossFade node at PANEL_RECT ─────────────────────────

struct Root {
    sizing: LayoutStyle,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Root {
    fn new(child: Box<dyn Widget>) -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(VIEWPORT.width))
                .with_height(Dimension::Px(VIEWPORT.height)),
            inline: vec![child],
            ids: Vec::new(),
        }
    }
}
impl Renderable for Root {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Root {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Root"
    }
    fn layout_style(&self) -> LayoutStyle {
        self.sizing
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        let drained = std::mem::take(&mut self.inline);
        for child in drained {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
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
        Some(StructuralPlacement::new(
            self.ids
                .iter()
                .map(|&id| StructuralChildPlacement::new(id, PANEL_RECT))
                .collect(),
        ))
    }
}

// ── Driving helpers ───────────────────────────────────────────────────────────

fn pump(rt: &mut Runtime, painter: &mut MockPainter, n: usize) {
    for _ in 0..n {
        rt.tick(&[], VIEWPORT, painter);
    }
}

/// Mount the CrossFade node keyed on `key` under a Root at PANEL_RECT, finalize
/// its trigger, settle the first build, and return `(runtime, painter, node_id)`.
fn mount(key: Signal<u64>) -> (Runtime, MockPainter, WidgetId) {
    let node: CrossFade<u64> = crossfade_from(key, |_k: &u64| Leaf);

    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).expect("nz")));
    let root = Root::new(Box::new(node) as Box<dyn Widget>);
    let (root_id, _) = rt.arena_mut().insert_dyn(Box::new(root) as Box<dyn Widget>);
    rt.set_root(root_id);

    // The CrossFade node is the Root's single child.
    let mut kids = Vec::new();
    rt.arena()
        .get(root_id)
        .expect("root resident")
        .children(&mut kids);
    let node_id = kids[0];

    // Install the trigger (the production app does this after mounting).
    let queue = rt.reactive_rebuild_queue_clone_for_test();
    {
        let arena_ref = rt.arena();
        let w = arena_ref.get(node_id).expect("node resident");
        let node = (w as &dyn ::std::any::Any)
            .downcast_ref::<CrossFade<u64>>()
            .expect("node is CrossFade<u64>");
        node.finalize(queue);
    }

    let mut painter = MockPainter::new();
    pump(&mut rt, &mut painter, 2);
    (rt, painter, node_id)
}

/// Whether the node reports an in-flight fade.
fn node_is_animating(rt: &Runtime, node_id: WidgetId) -> bool {
    let arena_ref = rt.arena();
    let Some(w) = arena_ref.get(node_id) else {
        return false;
    };
    let Some(node) = (w as &dyn ::std::any::Any).downcast_ref::<CrossFade<u64>>() else {
        return false;
    };
    node.__is_animating_for_test()
}

/// Perform ONE full swap+complete+drop cycle: flip the key, run the tick/drain
/// rebuild path (mints the new fade + promotes the prior child to outgoing),
/// advance the REAL animation clock past FADE_MS in sub-steps (pumping a paint
/// after each so the completion poll + queue_drop run), then drain the drop
/// queue + settle so the outgoing subtree's deferred teardown actually lands
/// before the next swap / the count is read.
fn one_swap_cycle(rt: &mut Runtime, painter: &mut MockPainter, key: &Signal<u64>, new_key: u64) {
    key.set(new_key);
    // Drive `rebuild` through the REAL tick/drain path (mints the tracks +
    // promotes prior incoming → outgoing).
    pump(rt, painter, 1);
    // Advance the REAL animation clock well past the 300ms fade in sub-steps
    // (the production about_to_wait cadence), pumping a paint after each tick so
    // the completion poll + any deferred drop run as they would each frame. This
    // is the SAME driver shape the behavioral witness
    // `behav_cf_lifecycle_real_tick_and_post_complete_hit_test.rs` uses.
    for _ in 0..8 {
        let _ = rt.advance_animations(Duration::from_millis(FADE_MS / 4));
        pump(rt, painter, 1);
    }
    // Land the deferred teardown of the just-completed outgoing subtree before
    // the next swap (so the change-guard sees `!is_animating()` and the slot
    // columns are read at a quiescent point).
    rt.drain_drop_queue_for_test_support();
    pump(rt, painter, 2);
}

// ── Leak-vector snapshot ──────────────────────────────────────────────────────

/// The per-swap OUTGOING-SUBTREE slot columns at one quiescent instant — the
/// columns the CF-LIFECYCLE deferred-teardown fix governs. A leaked (never
/// `queue_drop`'d) outgoing subtree moves both; the fix returns them to
/// baseline every swap. `signal` is carried alongside for REPORTING only (a
/// separate, un-gated leak — see the module header).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Columns {
    arena: usize,
    shadow: usize,
    signal: usize,
}

fn sample(rt: &Runtime) -> Columns {
    Columns {
        arena: rt.arena().len(),
        shadow: rt.shadow_total_node_count_for_test(),
        signal: SignalRuntime::signal_count(),
    }
}

/// The subtree-slot pair alone (the GATED columns), so a `signal`-only
/// divergence (the reported-not-gated separate leak) does not fail the gate.
fn slot_pair(c: Columns) -> (usize, usize) {
    (c.arena, c.shadow)
}

// ═════════════════════════════════════════════════════════════════════════════
//  THE SOAK
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn soak_crossfade_swap_no_slot_leak() {
    on_main(|| {
        // A REAL (non-instant) fade must be scheduled each swap, so force
        // reduce_motion OFF (the swap reads it via signal().peek()).
        set_reduce_motion_for_test(false);

        let outer = SignalScope::new();
        outer.run(|| {
            let key = Signal::new(0u64);
            let (mut rt, mut painter, node_id) = mount(key.clone());

            // ── WARM-UP to steady state ─────────────────────────────────────
            // The first swaps allocate the initial fade-track / coexistence
            // structures; run 2 full cycles BEFORE recording baseline so the
            // baseline is the true steady state (not the cold first build).
            let mut k = 0u64;
            for _ in 0..2 {
                k += 1;
                one_swap_cycle(&mut rt, &mut painter, &key, k);
            }

            // The warm-up cycles must have actually COMPLETED their fades — if
            // the node is stuck animating here, the fade never advanced (bug #1)
            // and the baseline would be measured mid-leak.
            assert!(
                !node_is_animating(&rt, node_id),
                "warm-up: after the warm-up cycles + drain the node must be in \
                 steady state (is_animating() == false). It is stuck `true` => the \
                 fade tracks orphaned (CF-LIFECYCLE bug #1): advance_animations never \
                 ticked them, so the OUTGOING fade never reached `elapsed >= duration`. \
                 FIX: wrap the rebuild drain in with_animation_scope \
                 (runtime.rs:9533 / 9883)."
            );

            // ── BASELINE ────────────────────────────────────────────────────
            let baseline = sample(&rt);

            // Non-vacuity: the baseline holds the node + its current child so the
            // bounded slot assert is meaningful.
            assert!(
                baseline.arena >= 2,
                "baseline must hold the node + its current child (arena={})",
                baseline.arena
            );

            // ── SOAK LOOP: N swaps, each completing + dropping its outgoing ──
            for _ in 0..SWAPS {
                k += 1;
                one_swap_cycle(&mut rt, &mut painter, &key, k);
            }

            // Final quiesce: the last swap's outgoing teardown has landed and no
            // fade is in flight.
            rt.drain_drop_queue_for_test_support();
            pump(&mut rt, &mut painter, 3);

            let after = sample(&rt);

            // ── GATE 1 (completion): the node reached steady state ──────────
            // Under bug #1 the very first fade sticks `is_animating()==true`
            // forever (orphaned tracks never tick), which also wedges every later
            // swap via the `is_animating()` change-guard (reactive.rs:1157). The
            // direct observable of "the fade never advanced".
            assert!(
                !node_is_animating(&rt, node_id),
                "GATE 1 (CF-LIFECYCLE bug #1 — fade completion): after {SWAPS} swaps \
                 the node must be in steady state (is_animating() == false). It is \
                 stuck `true` => the fade tracks orphaned (registry_handle=None): \
                 advance_animations never ticked them, the OUTGOING fade never \
                 completed, the paint completion poll never issued queue_drop, and the \
                 outgoing subtree leaked. FIX: wrap the rebuild drain in \
                 with_animation_scope so animated() captures a live registry handle."
            );

            // ── GATE 2 (no slot leak): subtree-slot columns return to baseline ─
            // The at-most-one in-flight subtree slack. We complete + drain every
            // swap, so the steady state must equal the warm-up baseline exactly;
            // allow a tiny N-INDEPENDENT constant so the gate tracks per-swap
            // growth (baseline + K·N), never a one-time constant. Under bug #1 the
            // stuck first fade leaves its outgoing subtree resident forever
            // (arena = baseline + 1, never freed), which this tolerance fails.
            const SLACK: usize = 1;

            let (a_arena, a_shadow) = slot_pair(after);
            let (b_arena, b_shadow) = slot_pair(baseline);

            assert!(
                a_arena <= b_arena + SLACK && a_shadow <= b_shadow + SLACK,
                "GATE 2 (CF-LIFECYCLE bug #1 — outgoing-subtree slot leak): after \
                 {SWAPS} swaps the OUTGOING-subtree slot columns must stay BOUNDED to \
                 the warm-up baseline (+{SLACK}), but at least one grew. \
                 arena {b_arena}->{a_arena}, \
                 shadow {b_shadow}->{a_shadow}. Each CrossFade swap promotes the prior \
                 incoming child to OUTGOING and must `queue_drop` it once the fade \
                 completes (reactive.rs:950-973). Under bug #1 the orphaned fade never \
                 completes, the outgoing subtree is never torn down, and its \
                 arena/shadow slots leak. FIX: wrap the rebuild drain in \
                 with_animation_scope so the fade advances + completes + the outgoing \
                 subtree is reclaimed."
            );

            // Tight corroboration: with the fix we complete + drain every swap, so
            // the slot pair should be EXACTLY baseline (the +SLACK above is only
            // for the at-most-one in-flight subtree, which the final quiesce drains
            // away). A divergence here is a residual per-swap slot leak.
            assert_eq!(
                slot_pair(after),
                slot_pair(baseline),
                "GATE 2 (tight): the OUTGOING-subtree slot pair must equal the \
                 warm-up baseline EXACTLY after {SWAPS} swaps + final quiesce. \
                 baseline={baseline:?} after={after:?}. A divergence is a leaked \
                 outgoing subtree the deferred queue_drop never freed."
            );

            // ── GATE 3 (no fade-track signal-cell leak): signal_count BOUNDED ─
            // Each swap mints two Animated<f32> fade tracks, each owning a
            // Signal<f32> graph cell that is NOT reclaimed on Animated drop (only
            // a SignalScope sweep frees a signal cell — scope.rs:135-141). BEFORE
            // the fix these node-level tracks were minted OUTSIDE any disposable
            // scope (reactive.rs:1193), binding to the never-disposed default
            // scope, so `signal` grew EXACTLY +2/swap (= baseline + 2·N). The fix
            // mints both tracks inside a per-swap SignalScope stored on the node
            // and replaced each swap; dropping the prior (spent) scope frees the
            // prior swap's two cells, so signal_count is now FLAT across N swaps:
            // only the CURRENT swap's two cells (held by the still-installed
            // track_scope until a next swap that never comes) remain — the SAME
            // at-most-one-in-flight residue present at the warm-up baseline.
            //
            // SIGNAL_SLACK is a TIGHT, N-INDEPENDENT constant (the at-most-one
            // in-flight swap's 2 cells). The growth that the fix kills was +2·N
            // (= +120 at N=60), so this gate is a real, falsifiable acceptance:
            // revert the fix and `after.signal` blows past `baseline + SLACK` by
            // ~120. Under the fix the delta is 0.
            const SIGNAL_SLACK: usize = 2;
            eprintln!(
                "REPORT soak_crossfade_swap_no_slot_leak: N={SWAPS} swaps. \
                 GATED slot pair baseline={:?} after={:?} (BOUNDED ✓). \
                 GATED signal cells {} -> {} (Δ={}, must be FLAT — fade-track \
                 Signal<f32> cells now swept per swap by the per-swap \
                 track_scope; see module header).",
                slot_pair(baseline),
                slot_pair(after),
                baseline.signal,
                after.signal,
                after.signal.saturating_sub(baseline.signal),
            );
            assert!(
                after.signal <= baseline.signal + SIGNAL_SLACK,
                "GATE 3 (fade-track signal-cell leak): after {SWAPS} swaps the \
                 signal-cell count must stay BOUNDED to the warm-up baseline \
                 (+{SIGNAL_SLACK}), but it grew. signal {} -> {} (Δ={}). Each \
                 CrossFade swap mints two Animated<f32> fade tracks (each owning a \
                 Signal<f32> graph cell); a signal cell is freed ONLY by its \
                 owning SignalScope's drop (scope.rs:135-141). The tracks MUST be \
                 minted inside a per-swap SignalScope (CrossFade::track_scope) that \
                 is replaced each swap so the prior swap's two cells are reclaimed. \
                 A Δ ≈ +2·N here means the tracks are binding to the never-disposed \
                 default scope (minted outside any disposable scope) and leaking \
                 +2/swap. FIX: mint both tracks inside a fresh SignalScope::run and \
                 store it on the node, dropping the prior scope LAST.",
                baseline.signal,
                after.signal,
                after.signal.saturating_sub(baseline.signal),
            );
        });
    });
}
