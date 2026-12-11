//! BEHAV (hunt712 C6) — CrossFade's INITIAL (seed) incoming fade track must be
//! minted inside a node-owned, droppable `SignalScope`, not the ambient scope.
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  THE BUG
//! ════════════════════════════════════════════════════════════════════════════
//!
//! `CrossFade::register_children` seeds the steady-state incoming track with a
//! bare `crate::animated(1.0, …)` (`reactive.rs:1342-1348`) — OUTSIDE any
//! node-owned `SignalScope`. The wrapped `Signal<f32>` cell therefore binds to
//! whatever scope is ambient at insert time (in production: the window/default
//! scope, which never disposes; a signal cell is freed ONLY by its owning
//! scope's drop, `scope.rs:135-141`).
//!
//! `rebuild` already does it right for PER-SWAP tracks: it mints them inside a
//! fresh per-swap `track_scope` (`reactive.rs:1472-1477`) and drops the prior
//! scope (`:1490`). But the FIRST swap overwrites `in_track` (`:1479`) — the
//! seed `Animated` drops (registry-deregister only), while its `Signal<f32>`
//! CELL stays resident in the ambient scope FOREVER. Same story on unmount
//! without any swap: node teardown drops `incoming_scope` + `track_scope`, but
//! the seed cell is owned by neither → +1 leaked cell per CrossFade node
//! lifetime.
//!
//! The soak gate (`soak_crossfade_swap_no_slot_leak.rs` GATE 3) cannot see
//! this: its baseline is sampled AFTER warm-up swaps, so the one-time seed
//! orphan is already inside the baseline.
//!
//! THE FIX: seed the track via the SAME `track_scope` mechanism `rebuild`
//! uses — mint a `SignalScope` in `register_children`, create the seed
//! `animated()` inside its `.run`, store it in `self.track_scope`. The first
//! swap's scope replacement (or the node's own field drop on unmount) then
//! frees the seed cell.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//! ARMS (all through the public harness — `signal_count` is the observable):
//!
//!   ARM 1 (main, RED pre-fix): mount → steady state → ONE swap + full settle.
//!     The steady-state signal residue must go from 1 cell (the seed track) to
//!     2 cells (the swap's out+in tracks): `post_swap == pre_swap + 1`. Under
//!     the bug the orphaned seed cell is RETAINED alongside the 2 new cells
//!     (`post_swap == pre_swap + 2`).
//!
//!   ARM 2 (edge, RED pre-fix): mount → UNMOUNT without any swap. Node
//!     teardown must free the node's sole owned cell (the seed track; the
//!     signal-free Leaf subtree mints none): `post_unmount == mounted − 1`
//!     (the still-alive Runtime's window-lifetime cells persist by design).
//!     Under the bug the seed cell (ambient-scope-owned) survives node
//!     teardown — teardown frees NOTHING: `post_unmount == mounted`.
//!
//!   ARM 3 (regression guard, GREEN pre-fix): after the first swap, N further
//!     swap+settle cycles keep `signal_count` EXACTLY FLAT (the already-fixed
//!     per-swap track leak must not regress while touching this code).
//!
//! AP#18 revert-replay: revert the `register_children` seed-scope fix (back to
//! the bare `crate::animated(1.0, …)` seed) → ARM 1 fails (`+2` not `+1`) and
//! ARM 2 fails (`post_unmount == mounted`, teardown frees nothing). Restore →
//! GREEN.
//!
//! DO NOT delete / `#[ignore]` / weaken / invert.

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
// single-worker serializer runs each test body on ONE worker thread so the
// thread-affinity flake (task_7cb0d392) cannot fire. All three arms share the
// worker, so their bodies (and their `signal_count` reads) are serialized; each
// arm measures only DELTAS against baselines it samples itself.

use openapp_test_worker::on_main;

// ── Geometry / fixture (the `soak_crossfade_swap_no_slot_leak.rs` shape) ──────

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

/// The fade duration the production `CrossFade::rebuild` seeds (reactive.rs).
const FADE_MS: u64 = 300;

const LEAF: Size = Size {
    width: 40.0,
    height: 40.0,
};

/// A signal-free leaf: the per-key subtree mints ZERO cells, so every
/// `signal_count` delta in this file is attributable to the CrossFade node's
/// OWN track cells (seed + per-swap fades) — no subtree noise.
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

    let mut kids = Vec::new();
    rt.arena()
        .get(root_id)
        .expect("root resident")
        .children(&mut kids);
    let node_id = kids[0];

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

/// ONE full swap+complete+drop cycle (the soak's driver shape): flip the key,
/// run the real tick/drain rebuild, advance the REAL animation clock past
/// FADE_MS in sub-steps (paint after each so the completion poll + queue_drop
/// run), then drain the drop queue + settle to a quiescent point.
fn one_swap_cycle(rt: &mut Runtime, painter: &mut MockPainter, key: &Signal<u64>, new_key: u64) {
    key.set(new_key);
    pump(rt, painter, 1);
    for _ in 0..8 {
        let _ = rt.advance_animations(Duration::from_millis(FADE_MS / 4));
        pump(rt, painter, 1);
    }
    rt.drain_drop_queue_for_test_support();
    pump(rt, painter, 2);
}

// ═════════════════════════════════════════════════════════════════════════════
//  ARM 1 — the seed cell must be reclaimed by the FIRST swap
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn first_swap_reclaims_seed_track_cell() {
    on_main(|| {
        // Force reduce-motion OFF, and pre-materialize the lazily-minted
        // PROCESS-GLOBAL accessibility signal (accessibility.rs:346-371 —
        // its first read, which otherwise happens inside the first swap's
        // rebuild, mints one cell) so every `signal_count` delta below is
        // attributable to the CrossFade node's own track cells.
        set_reduce_motion_for_test(false);
        let _ = openapp_style::AccessibilityPreferences::signal();

        let outer = SignalScope::new();
        outer.run(|| {
            let key = Signal::new(0u64);
            let pre_mount = SignalRuntime::signal_count();

            let (mut rt, mut painter, _node_id) = mount(key.clone());
            let pre_swap = SignalRuntime::signal_count();

            // Non-vacuity: the mounted node's steady state holds the seed
            // incoming-track cell (the Leaf subtree mints none), so the
            // pre-swap residue this arm gates against genuinely exists.
            assert!(
                pre_swap > pre_mount,
                "non-vacuity: mounting the CrossFade must mint at least the seed \
                 incoming-track Signal<f32> cell (pre_mount={pre_mount}, \
                 pre_swap={pre_swap}); if this fails the fixture no longer \
                 exercises the seed track at all"
            );

            // ONE swap, fully completed + drained.
            one_swap_cycle(&mut rt, &mut painter, &key, 1);
            let post_swap = SignalRuntime::signal_count();

            // Steady-state residue — V2 SEMANTIC CHANGE (signals-v2): cells
            // reclaim when their LAST OWNING HANDLE drops (the graveyard
            // drains inside the cycle's pumped flushes), not when a track
            // scope is replaced. After one COMPLETED swap the outgoing fade
            // track's handles are gone (its cell reclaimed at completion) and
            // the seed cell's owner was dropped by the swap, so the resident
            // track population returns to exactly ONE cell — the current
            // incoming track — i.e. the count is EXACTLY FLAT vs pre-swap
            // (v1's steady state held 2 track cells in the node's track
            // scope, hence the old `pre_swap + 1` expectation). A LEAKED seed
            // (a still-held ambient co-owner) would land at pre_swap + 1 or
            // higher and still fails this arm.
            assert_eq!(
                post_swap, pre_swap,
                "ARM 1 (hunt712 C6, signals-v2): after ONE completed + drained \
                 swap the signal-cell count must be EXACTLY FLAT vs pre-swap \
                 (the incoming track cell replaces the seed cell; the completed \
                 outgoing track reclaimed on last-handle drop). \
                 pre_mount={pre_mount} pre_swap={pre_swap} post_swap={post_swap}. \
                 A count above pre_swap means a track cell survived its swap — \
                 a retained co-owning handle (registry/ambient capture) is \
                 keeping it alive."
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════════
//  ARM 2 (edge) — unmount WITHOUT any swap must free the seed cell
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn unmount_without_swap_frees_seed_track_cell() {
    on_main(|| {
        // Same pre-materialization as ARM 1 (see there). The runtime itself
        // mints window-lifetime cells at mount and STAYS ALIVE across the
        // unmount, so this arm gates the DELTA the node teardown must produce:
        // all three node-owned cells (seed track, selected hit-child identity,
        // mount publication) must be freed; the Leaf subtree mints none.
        set_reduce_motion_for_test(false);
        let _ = openapp_style::AccessibilityPreferences::signal();

        let outer = SignalScope::new();
        outer.run(|| {
            let key = Signal::new(0u64);
            let pre_mount = SignalRuntime::signal_count();

            let (mut rt, mut painter, node_id) = mount(key.clone());

            // Non-vacuity: the seed cell is resident while mounted.
            let mounted = SignalRuntime::signal_count();
            assert!(
                mounted > pre_mount,
                "non-vacuity: mounting must mint the seed track cell \
                 (pre_mount={pre_mount}, mounted={mounted})"
            );

            // UNMOUNT the whole CrossFade node — no swap ever happened. This is
            // the production teardown path (deferred drop queue → arena remove →
            // node fields drop).
            rt.remove_widget(node_id);
            pump(&mut rt, &mut painter, 2);
            rt.drain_drop_queue_for_test_support();
            pump(&mut rt, &mut painter, 2);

            let post_unmount = SignalRuntime::signal_count();
            assert_eq!(
                post_unmount,
                mounted - 3,
                "unmount must free all three node-owned signals: the seed animation \
                 track, selected hit-child identity and mount publication. Runtime-owned cells \
                 remain alive. pre_mount={pre_mount} mounted={mounted} \
                 post_unmount={post_unmount}"
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════════
//  ARM 3 (regression guard) — the per-swap track leak stays fixed
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn multi_swap_soak_signal_count_stays_flat() {
    on_main(|| {
        set_reduce_motion_for_test(false);

        let outer = SignalScope::new();
        outer.run(|| {
            let key = Signal::new(0u64);
            let (mut rt, mut painter, _node_id) = mount(key.clone());

            // Reach the post-first-swap steady state (2 current track cells),
            // then soak: every further swap must be net-zero on signal_count —
            // the per-swap track_scope replacement frees the prior swap's 2
            // cells as it mints the next 2. This is the (already-fixed)
            // per-swap leak's regression guard; it must stay EXACTLY flat while
            // the seed-scope fix touches the same track_scope plumbing.
            let mut k = 0u64;
            k += 1;
            one_swap_cycle(&mut rt, &mut painter, &key, k);
            let steady = SignalRuntime::signal_count();

            const SOAK_SWAPS: u64 = 10;
            for _ in 0..SOAK_SWAPS {
                k += 1;
                one_swap_cycle(&mut rt, &mut painter, &key, k);
            }
            let after = SignalRuntime::signal_count();

            assert_eq!(
                after, steady,
                "ARM 3 (regression guard — per-swap fade-track leak): \
                 signal_count must stay EXACTLY FLAT across {SOAK_SWAPS} \
                 completed swaps (steady={steady}, after={after}). Growth here \
                 means the per-swap track_scope replacement stopped freeing the \
                 prior swap's two Signal<f32> cells (reactive.rs rebuild step 4)."
            );
        });
    });
}
