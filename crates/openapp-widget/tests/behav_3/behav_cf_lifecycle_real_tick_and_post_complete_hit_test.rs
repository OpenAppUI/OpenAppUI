//! CARD CF-LIFECYCLE — band-aid-immune RED witnesses for the two CrossFade
//! lifecycle bugs (#1 orphaned fade tracks, #8 post-complete hit-test leak).
//!
//! ════════════════════════════════════════════════════════════════════════════
//!  TWO bugs, ONE card. Both witnesses drive the REAL production node
//!  (`crossfade_from` → `CrossFade<K>`) through the REAL drivers — NOT the
//!  `__snap_outgoing_track_to_for_test` / `__set_track_values_for_test`
//!  back-doors that bypass the animation registry (those hide bug #1, a NAMED
//!  coverage gap: the only existing behavioral CrossFade witness
//!  `behav_p58_crossfade_outgoing_dropped_after_fade.rs` completes the fade via
//!  `__snap_outgoing_track_to_for_test`, which sets the track value directly and
//!  never consults whether the track was ever REGISTERED with the runtime's
//!  animation registry).
//!
//! ─────────────────────────────────────────────────────────────────────────────
//! WITNESS A (bug #1, HIGH) — the fade tracks must be REGISTERED with the
//!   runtime animation registry so `advance_animations` (the REAL production
//!   driver, `about_to_wait` → `runtime.rs:1470`) actually ticks them.
//!
//!   `CrossFade::rebuild` mints its two `Animated<f32>` fade tracks via
//!   `crate::animated(...)` (`reactive.rs:1168-1171`). `animated()`
//!   (`animation.rs:617-641`) registers the new track with whatever animation
//!   registry is on the thread-local scope stack AT THAT MOMENT — and captures
//!   `registry_handle = None` if NO scope is installed. `rebuild` runs from
//!   `Runtime::tick` → `drain_reactive_rebuilds` (`runtime.rs:9199`), which —
//!   unlike `dispatch_event` (`runtime.rs:4079`) and `scope_run`
//!   (`runtime.rs:1885`) — does NOT install `with_animation_scope`. So the
//!   freshly-minted tracks get `registry_handle = None`, are NEVER added to the
//!   registry `advance_animations` iterates, and the fade NEVER advances:
//!   the incoming opacity is stuck at 0.0, `is_animating()` is stuck `true`
//!   forever, and the outgoing subtree is never `queue_drop`'d (unbounded leak).
//!
//!   This witness performs a key swap (driving `rebuild` through the real
//!   tick/drain path), then advances the REAL animation clock via
//!   `Runtime::advance_animations(...)` past the 300 ms fade duration, and
//!   asserts on the production observable `Animated::value_signal()`:
//!     A1. the INCOMING opacity has advanced toward 1.0 (it is stuck at 0.0
//!         while the track is orphaned), and
//!     A2. `is_animating()` has flipped `false` (it is stuck `true` forever
//!         while the track is orphaned).
//!   Both fail TODAY because `advance_animations` never sees the orphaned
//!   tracks. They green ONLY when `drain_reactive_rebuilds` runs inside an
//!   installed animation scope so `animated()` captures a live registry handle.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//! WITNESS B (bug #8, MED) — the fading-OUT subtree must be hit-test-INERT in
//!   EVERY window, including the window AFTER the fade completes but BEFORE the
//!   next paint runs the completion poll that clears `outgoing_id`.
//!
//!   `CrossFade::hit_test_children` (`reactive.rs:1008-1021`) pushes the
//!   outgoing id ONLY when `!is_animating()`. That is BACKWARDS for the
//!   post-complete window: once the fade COMPLETES (`is_animating() == false`)
//!   but the next paint has not yet run the completion poll
//!   (`reactive.rs:932-950`) that clears `outgoing_id`, the slot is still
//!   `Some`, so `hit_test_children` PUSHES it → the invisible, fading-away,
//!   eligible-for-teardown subtree becomes hit-testable again.
//!
//!   This witness drives the real node into exactly that
//!   fade-complete-pre-paint state (complete the fade, do NOT pump a paint), then
//!   hit-tests a point INSIDE the outgoing subtree's real bounds through the REAL
//!   production hit-test path (`test_support::hit_test` over
//!   `rt.bounds_for_test_support()`) and asserts the resolved PATH does NOT
//!   contain `outgoing_id`. Fails TODAY because `hit_test_children` re-admits the
//!   outgoing id once `!is_animating()`. Greens ONLY when `hit_test_children`
//!   never pushes the outgoing id (the fading-out subtree is inert in EVERY
//!   window).
//!
//! ─────────────────────────────────────────────────────────────────────────────
//! AP#18 revert-replay:
//!   - Revert the `with_animation_scope` wrap around `drain_reactive_rebuilds`
//!     (`runtime.rs:9199`) → the tracks orphan again → Witness A re-REDs.
//!   - Revert `hit_test_children` to push the outgoing id when `!is_animating()`
//!     → the post-complete window re-admits the outgoing id → Witness B re-REDs.
//!
//! DO NOT delete / `#[ignore]` / weaken / invert. These are falsifiable
//! acceptance gates on the production drivers, not proxies.

#![forbid(unsafe_code)]

use openapp_widget::WidgetInternals;
use std::num::NonZeroU64;
use std::time::Duration;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::test_support::hit_test;
use openapp_widget::{
    crossfade_from, CrossFade, LayoutStyle, PaintCtx, Renderable, Runtime,
    StructuralChildPlacement, StructuralPlacement, TaffyStyleContribution, Widget, WidgetArena,
};

// ── `on_main` single-worker serializer (canonical crate template) ─────────────
//
// The `openapp-signals` runtime is main-thread-pinned (`assert_main_thread`); a
// single-worker serializer runs every test body on ONE worker thread so the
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

// The fade duration the production `CrossFade::rebuild` seeds (reactive.rs:1168).
const FADE_MS: u64 = 300;

// ── A trivial leaf the CrossFade builds per key ───────────────────────────────

// A small FIXED leaf size. The CrossFade is a FILL wrapper; mid-fade it carries
// TWO children, which Taffy flows as a flex row INSIDE the node's panel. A small
// fixed size keeps both leaves resident WITHIN the panel (so the node's own rect
// contains them and the hit-test can descend into either) and DISJOINT (so a
// probe at the outgoing leaf's center is unambiguous).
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
/// its trigger, settle the first build, and return `(runtime, painter, node_id,
/// root_id)`.
fn mount(key: Signal<u64>) -> (Runtime, MockPainter, WidgetId, WidgetId) {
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
    (rt, painter, node_id, root_id)
}

/// The CrossFade node's CURRENT (incoming) child id — first entry of `children()`.
fn swap_node_child_id(rt: &Runtime, node_id: WidgetId) -> Option<WidgetId> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id)?;
    let node = (w as &dyn ::std::any::Any).downcast_ref::<CrossFade<u64>>()?;
    let mut kids = Vec::new();
    node.children(&mut kids);
    kids.first().copied()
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

/// The node's INCOMING (fading-IN, 0.0 → 1.0) track opacity, read through the
/// production `child_group_opacity` accessor for the incoming child — the exact
/// value `paint_subtree` composites the incoming subtree at.
fn incoming_opacity(rt: &Runtime, node_id: WidgetId) -> Option<f32> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id)?;
    let node = (w as &dyn ::std::any::Any).downcast_ref::<CrossFade<u64>>()?;
    let incoming = swap_node_child_id(rt, node_id)?;
    node.child_group_opacity(incoming)
}

// ═════════════════════════════════════════════════════════════════════════════
//  WITNESS A — bug #1: the fade tracks must REGISTER + advance under the REAL
//  `advance_animations` driver.
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn cf_lifecycle_fade_tracks_advance_under_real_advance_animations() {
    on_main(|| {
        // Deterministic: a REAL (non-instant) fade must be scheduled, so force
        // reduce_motion OFF (the swap reads it via signal().peek()).
        set_reduce_motion_for_test(false);

        let outer = SignalScope::new();
        outer.run(|| {
            let key = Signal::new(0u64);
            let (mut rt, mut painter, node_id, _root_id) = mount(key.clone());

            // Baseline: steady-state, NOT animating, incoming opacity 1.0.
            assert!(
                !node_is_animating(&rt, node_id),
                "setup: before any swap the node must be in steady state \
                 (is_animating() == false)"
            );

            // ── THE SWAP — drives `rebuild` through the REAL tick/drain path
            //    (Runtime::tick → flush_signals → drain_reactive_rebuilds), the
            //    exact path that mints the two fade tracks via `crate::animated`. ─
            key.set(1);
            pump(&mut rt, &mut painter, 1);

            // The swap seeded the tracks (outgoing 1->0, incoming 0->1), so the
            // node is animating and the incoming track starts near 0.0.
            assert!(
                node_is_animating(&rt, node_id),
                "control: immediately after the swap the node must report an \
                 in-flight fade (is_animating() == true) — the two fade tracks were \
                 seeded by rebuild()"
            );
            let in0 = incoming_opacity(&rt, node_id)
                .expect("incoming track must be seeded after the swap");
            assert!(
                in0 <= 0.05,
                "control: the freshly-seeded INCOMING fade track must start near 0.0 \
                 (fading in), got {in0}"
            );

            // ── DRIVE THE REAL ANIMATION CLOCK ──────────────────────────────────
            // `advance_animations` is the production driver (`about_to_wait` →
            // runtime.rs:1470). It ticks ONLY tracks REGISTERED with this
            // runtime's animation registry. If `rebuild` minted the tracks
            // OUTSIDE an installed animation scope (bug #1), `animated()` captured
            // `registry_handle = None` → the tracks are NOT in the registry → this
            // advances NOTHING and the asserts below FAIL.
            //
            // Advance well past the 300 ms fade so a registered, ticking track is
            // unambiguously COMPLETE. Split into several sub-ticks (the production
            // about_to_wait cadence) so a single huge delta cannot mask a
            // mid-flight stall.
            for _ in 0..8 {
                let _ = rt.advance_animations(Duration::from_millis(FADE_MS / 4));
                // Pump a paint so the completion poll + any deferred drop run, as
                // they would each production frame after an animation tick.
                pump(&mut rt, &mut painter, 1);
            }

            // ── ASSERTION A1: the INCOMING opacity has ADVANCED toward 1.0 ──────
            // It is STUCK at ~0.0 while the track is orphaned (advance_animations
            // never ticks it). After ~600ms of real advance on a 300ms fade a
            // ticking track is fully faded in (1.0).
            let in_now = incoming_opacity(&rt, node_id);
            assert!(
                in_now.map(|v| v >= 0.99).unwrap_or(true),
                "BUG #1 (orphaned fade tracks): after advancing the REAL animation \
                 clock (advance_animations) well past the {FADE_MS}ms fade, the INCOMING \
                 opacity must have advanced to ~1.0 (fully faded in). Got {in_now:?}. It \
                 is STUCK near 0.0 because CrossFade::rebuild minted its Animated<f32> \
                 tracks via crate::animated() while running in \
                 drain_reactive_rebuilds (runtime.rs:9199) — a path that, unlike \
                 dispatch_event (4079) and scope_run (1885), does NOT install \
                 with_animation_scope. So animated() (animation.rs:629) captured \
                 registry_handle=None, the tracks were never added to the registry \
                 advance_animations iterates, and the fade never advanced. FIX: wrap \
                 drain_reactive_rebuilds in with_animation_scope(&self.animations, ...)."
            );

            // ── ASSERTION A2: is_animating() has flipped FALSE ──────────────────
            // It is STUCK `true` forever while the track is orphaned (the track's
            // `elapsed` never accumulates, so is_animating() can never reach the
            // `elapsed >= duration` completion). A ticked track completes.
            assert!(
                !node_is_animating(&rt, node_id),
                "BUG #1 (orphaned fade tracks): after advancing the REAL animation \
                 clock past the {FADE_MS}ms fade, is_animating() must have flipped FALSE \
                 (the fade COMPLETED). It is STUCK `true` forever because the orphaned \
                 tracks (registry_handle=None) are never ticked by advance_animations, \
                 so their `elapsed` never accumulates to `duration` — the completion \
                 poll never issues queue_drop and the outgoing subtree leaks. FIX: run \
                 drain_reactive_rebuilds inside with_animation_scope so animated() \
                 captures a live registry handle."
            );
        });
    });
}

// ═════════════════════════════════════════════════════════════════════════════
//  WITNESS B — bug #8: the fading-OUT subtree is hit-test-INERT in the
//  fade-complete-pre-paint window.
// ═════════════════════════════════════════════════════════════════════════════

/// Complete the node's outgoing fade WITHOUT a paint — `snap_to(0.0)` flips
/// `is_animating()` false while leaving `outgoing_id` still `Some` (the paint
/// completion poll, which clears it, has NOT run). This is the exact
/// post-complete-pre-paint window bug #8 lives in. (This is the ONLY place the
/// __test-support snap is used, and ONLY to establish the `is_animating()==false`
/// state independent of bug #1 — the hit-test assertion does NOT depend on
/// whether the track was registered.)
fn complete_fade_without_paint(rt: &Runtime, node_id: WidgetId) {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id).expect("node resident");
    let node = (w as &dyn ::std::any::Any)
        .downcast_ref::<CrossFade<u64>>()
        .expect("node is CrossFade<u64>");
    assert!(
        node.__snap_outgoing_track_to_for_test(0.0),
        "the outgoing fade track must be seeded (a swap must have occurred) before \
         completing it"
    );
}

#[test]
fn cf_lifecycle_outgoing_inert_in_post_complete_pre_paint_window() {
    on_main(|| {
        set_reduce_motion_for_test(false);

        let outer = SignalScope::new();
        outer.run(|| {
            let key = Signal::new(0u64);
            let (mut rt, mut painter, node_id, root_id) = mount(key.clone());

            // The OUTGOING child id — the subtree that will fade away.
            let outgoing_id =
                swap_node_child_id(&rt, node_id).expect("baseline child must be resident");

            // ── THE SWAP ────────────────────────────────────────────────────────
            key.set(1);
            pump(&mut rt, &mut painter, 1);

            let incoming_id =
                swap_node_child_id(&rt, node_id).expect("after-swap child must be resident");
            assert_ne!(
                incoming_id, outgoing_id,
                "the swap must mint a NEW child id (genuine subtree swap)"
            );
            assert!(
                node_is_animating(&rt, node_id),
                "control: mid-fade the node must report is_animating() == true"
            );

            // The outgoing subtree's REAL bounds (published by the layout pass
            // during the coexistence window — the outgoing id is still in
            // children() so it is laid out + bounds-published). It FILLs the panel.
            let outgoing_rect = rt
                .bounds_for_test_support()
                .get(outgoing_id)
                .expect("outgoing leaf must have real bounds during the fade");
            let probe = openapp_geo::space::Point::new(
                outgoing_rect.origin.x + outgoing_rect.size.width * 0.5,
                outgoing_rect.origin.y + outgoing_rect.size.height * 0.5,
            );

            // ── ENTER THE POST-COMPLETE-PRE-PAINT WINDOW ────────────────────────
            // Complete the fade (is_animating() flips false) WITHOUT pumping a
            // paint — so the completion poll has NOT yet cleared `outgoing_id`.
            complete_fade_without_paint(&rt, node_id);
            assert!(
                !node_is_animating(&rt, node_id),
                "control: after completing the fade the node must report \
                 is_animating() == false"
            );
            // The outgoing id is STILL resident + STILL in children() (no paint
            // ran the completion poll) — the exact window bug #8 lives in.
            assert!(
                rt.arena().get(outgoing_id).is_some(),
                "control: in the post-complete-pre-paint window the outgoing subtree \
                 is still arena-resident (the paint completion poll that issues \
                 queue_drop has NOT run yet)"
            );

            // ── LOAD-BEARING ASSERTION (the RED point) ──────────────────────────
            // A point inside the outgoing subtree's real bounds, hit-tested through
            // the REAL production path, must NOT resolve into the outgoing id.
            let path = hit_test(&rt.arena(), rt.bounds_for_test_support(), root_id, probe);
            assert!(
                !path.contains(&outgoing_id),
                "BUG #8 (post-complete hit-test leak): in the window AFTER the fade \
                 completes (is_animating() == false) but BEFORE the next paint clears \
                 outgoing_id, a point {probe:?} inside the OUTGOING subtree's bounds \
                 ({outgoing_rect:?}) resolved to a hit-test path {path:?} that CONTAINS \
                 the invisible, fading-away, eligible-for-teardown outgoing id \
                 (WidgetId={}). The fading-out subtree must be hit-test-INERT in EVERY \
                 window. RED today because CrossFade::hit_test_children \
                 (reactive.rs:1008-1021) pushes the outgoing id when !is_animating() — \
                 backwards for this window. FIX: never push outgoing_id from \
                 hit_test_children.",
                outgoing_id.raw().get(),
            );

            // The incoming subtree must remain hit-testable (only the outgoing is
            // inert) — proves the fix did not over-broadly drop the whole node.
            let in_rect = rt
                .bounds_for_test_support()
                .get(incoming_id)
                .expect("incoming leaf must have real bounds");
            let in_probe = openapp_geo::space::Point::new(
                in_rect.origin.x + in_rect.size.width * 0.5,
                in_rect.origin.y + in_rect.size.height * 0.5,
            );
            let in_path = hit_test(&rt.arena(), rt.bounds_for_test_support(), root_id, in_probe);
            assert!(
                in_path.contains(&incoming_id),
                "the INCOMING subtree must stay hit-testable in the post-complete \
                 window (only the outgoing subtree is inert). Path {in_path:?} did not \
                 contain incoming id (WidgetId={}).",
                incoming_id.raw().get(),
            );
        });
    });
}
