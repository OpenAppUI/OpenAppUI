//! BEHAVIORAL witness — CrossFade reduce-motion instant-swap.
//!
//! ════════════════════════════════════════════════════════════════════
//!  GREEN once phase5.8-StyleCascade card `p58-10` lands (this card).
//! ════════════════════════════════════════════════════════════════════
//!
//! **Phase 5.8 — entry `crossfade` (group opacity + CrossFade).**
//!
//! This is an AP#15 band-aid-immune witness. It asserts the spec-mandated
//! downstream observable — the REAL arena residency of the OUTGOING subtree
//! across the production deferred-teardown clock (`Runtime::tick` →
//! `drop_queue` drain → `remove_widget_now`) — plus the node's
//! `is_animating()` state. Never a return value, a trace event, or a
//! `NextWake` proxy.
//!
//! # The contract (re-derived against this tree, p58-09 + p58-10 landed)
//!
//! `CrossFade<K>` (`crates/openapp-widget/src/reactive.rs`) carries TWO
//! child slots alive simultaneously during a fade (outgoing 1→0, incoming
//! 0→1, two `Animated<f32>` tracks per `animation.rs:452`) and DEFERS
//! teardown of the outgoing slot until the fade completes — issuing
//! `ctx.queue_drop(outgoing)` (`paint.rs:431`) only once
//! `is_animating() == false`. The REDUCE-MOTION contract (p58-10) is the
//! inverse: at SWAP time `CrossFade::rebuild` reads
//! `AccessibilityPreferences::signal().peek().reduce_motion` (the
//! `disclosure_group.rs:371-373` idiom; the same flag `Animated::animate_to`
//! itself honors at `animation.rs:498-501`) and, when set, SHORT-CIRCUITS
//! to an INSTANT swap — snap incoming to 1.0 AND `remove_widget(outgoing)`
//! the SAME settle window (`runtime.rs:9531`, the deferred-drop enqueue the
//! paint-time `ctx.queue_drop` also pushes into), with no fade frames.
//!
//! # What this witness drives (the production path)
//!
//! It mounts the REAL `crossfade_from(key, build)` node under a Root,
//! installs its keying trigger via `finalize(queue)` (exactly as the app
//! does after mounting), and drives a genuine `PartialEq` key change. The
//! trigger fires inside `flush_signals()` and the Step-5
//! `drain_reactive_rebuilds` runs the node's `rebuild` — which, under
//! `reduce_motion = true`, takes the instant-swap arm and enqueues the
//! outgoing's deferred drop. The next tick's top-of-frame `drop_queue`
//! drain runs `remove_widget_now`, freeing the outgoing subtree's arena /
//! Taffy / AX / subscription slots. The assertions read REAL arena
//! residency (`WidgetArena::get`) over REAL production teardown.
//!
//! # Why the explicit drop is load-bearing (band-aid immunity)
//!
//! `Animated::animate_to` already snaps under reduce-motion
//! (`animation.rs:498-501`), so even the FADE arm would visually snap. But
//! the PRIMARY assertion is arena RESIDENCY, not visual state: the outgoing
//! subtree must be `queue_drop`'d the SAME settle window. No track-level
//! snap can free the arena slot — only a swap-time `remove_widget(outgoing)`
//! can. A fix that only snapped the track would leave the outgoing resident
//! and the witness RED.
//!
//! # AP#18 revert-replay
//!
//! Revert the reduce-motion branch (so the swap always fades) → under
//! reduce-motion the outgoing again stays resident across the fade and
//! `is_animating()` is again `true` immediately after the swap → this
//! witness re-REDs at both load-bearing assertions. Replace the
//! reduce-motion-arm `remove_widget(outgoing)` with only a track snap → the
//! visual snaps but the outgoing slot is never enqueued → the PRIMARY
//! residency assertion re-REDs (band-aid-immune). The witness is a
//! falsifiable acceptance gate for the reduce-motion wiring, not a proxy.
//!
//! # DO NOT delete / DO NOT `#[ignore]` / DO NOT weaken or invert.
//! See `docs/build/WORKFLOW_PLANNING_GUIDE.md` § "RED tests on `main` are
//! the point".
//!
//! # Registry
//! `docs/build/phase5.8-StyleCascade/INDEX.md` (entry `crossfade`).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_widget::{
    crossfade_from, CrossFade, LayoutStyle, PaintCtx, Renderable, Runtime, Widget, WidgetArena,
};

// ── Singleton worker (P1.1 thread-affinity routing) ───────────────────
//
// The `openapp-signals` runtime is main-thread-pinned (`assert_main_thread`)
// and the `reduce_motion` accessibility signal lives on it; `on_main` runs
// every body on ONE worker thread so the thread-affinity flake
// (task_7cb0d392) cannot fire.

use openapp_test_worker::on_main;

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 400.0,
};

// ── Fixtures (inline so the assertions stay inside `openapp-widget`'s
//    dependency graph — the upstream Container/Column impls live in
//    `openapp-widgets`, which depends on THIS crate; putting fixtures
//    there would invert the dep direction — mirrors
//    `tests/p58_group_opacity_push_pop_balance.rs`). ─────────────────────

/// A trivial leaf occupying one arena slot + Taffy node, so each CrossFade
/// child subtree is a real, registered, torn-down-when-removed widget.
struct FadeLeaf;

impl Renderable for FadeLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FadeLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FadeLeaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 40.0,
            height: 40.0,
        }))
    }
}

/// The ROOT — fixed viewport so the dirty cascade stops here; holds the
/// CrossFade node as its single child.
struct Root {
    sizing: LayoutStyle,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Root {
    fn new(child: impl Widget + 'static) -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(VIEWPORT.width))
                .with_height(Dimension::Px(VIEWPORT.height)),
            inline: vec![Box::new(child)],
            ids: Vec::new(),
        }
    }
}
impl Renderable for Root {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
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
        self.ids.reserve(drained.len());
        for child in drained {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
}

// ── Harness helpers ────────────────────────────────────────────────────

/// Pump `n` frames so the Step-5 reactive rebuild + the next-tick top
/// `drop_queue` drain land.
fn pump(rt: &mut Runtime, painter: &mut MockPainter, n: usize) {
    for _ in 0..n {
        rt.tick(&[], VIEWPORT, painter);
    }
}

/// The CrossFade node's CURRENT (incoming / visible) child id — the first
/// entry of its `children()` (the incoming id is surfaced first; the
/// outgoing id, when a fade is in flight, follows it).
fn node_child_id(rt: &Runtime, node_id: WidgetId) -> Option<WidgetId> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id)?;
    let node = (w as &dyn std::any::Any).downcast_ref::<CrossFade<u64>>()?;
    let mut kids = Vec::new();
    node.children(&mut kids);
    kids.first().copied()
}

/// Whether the CrossFade node reports an in-flight fade — the node-agnostic
/// `is_animating()` observable (the same value its `children()` dual-slot
/// gate + its completion poll consult).
fn node_is_animating(rt: &Runtime, node_id: WidgetId) -> bool {
    let arena_ref = rt.arena();
    let Some(w) = arena_ref.get(node_id) else {
        return false;
    };
    let Some(node) = (w as &dyn std::any::Any).downcast_ref::<CrossFade<u64>>() else {
        return false;
    };
    node.__is_animating_for_test()
}

// ── The witness ────────────────────────────────────────────────────────

#[test]
fn crossfade_reduce_motion_swaps_instantly_no_fade_residency() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Reduce-motion ON for the WHOLE swap (the production CrossFade
            // reads this flag at swap time). Goes through the production
            // install path so the witness exercises the same wiring as app
            // startup.
            openapp_widget::animation::set_reduce_motion_for_test(true);
            assert!(
                openapp_style::AccessibilityPreferences::signal()
                    .peek()
                    .reduce_motion,
                "test setup: reduce_motion must be ON for this witness"
            );

            // Keying signal lives OUTSIDE `build` (the canonical reactive-node
            // shape). Start at 0; swap to 1 to drive a single genuine key
            // change.
            let key = Signal::new(0u64);
            let node: CrossFade<u64> = crossfade_from(key.clone(), |_k: &u64| FadeLeaf);
            let root = Root::new(node);

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let (root_id, _h) = runtime
                .arena_mut()
                .insert_dyn(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);

            // The CrossFade node is the Root's single child.
            let mut root_kids: Vec<WidgetId> = Vec::new();
            runtime
                .arena()
                .get(root_id)
                .expect("root present")
                .children(&mut root_kids);
            assert_eq!(
                root_kids.len(),
                1,
                "test setup: Root has exactly one child (the CrossFade node)"
            );
            let node_id = root_kids[0];

            // Install the keying trigger (the production app does this after
            // mounting + set_root).
            let queue = runtime.reactive_rebuild_queue_clone_for_test();
            {
                let arena_ref = runtime.arena();
                let w = arena_ref.get(node_id).expect("node resident");
                let node = (w as &dyn std::any::Any)
                    .downcast_ref::<CrossFade<u64>>()
                    .expect("node is CrossFade<u64>");
                node.finalize(queue);
            }

            // Settle the initial build + layout + clocks.
            let mut painter = MockPainter::default();
            runtime.layout(VIEWPORT);
            pump(&mut runtime, &mut painter, 2);

            // The outgoing-to-be is the currently-visible incoming subtree.
            let outgoing_id =
                node_child_id(&runtime, node_id).expect("baseline child must be resident");

            // Setup sanity: the outgoing subtree IS a registered arena slot
            // (proves the production teardown path below is non-vacuous — a
            // never-inserted child cannot make `arena.get(..).is_none()`
            // false-pass).
            assert!(
                runtime.arena().get(outgoing_id).is_some(),
                "test setup: the outgoing subtree (id {outgoing_id:?}) must be a \
                 registered arena slot before the swap"
            );

            // ── DRIVE THE SWAP through the production reactive path — with NO
            //    PAINT between the rebuild and the residency check. ──────────
            //
            // A genuine `PartialEq` key change (0 -> 1). The no-paint driver
            // runs the EXACT Step-4 `flush_signals()` + Step-5
            // `drain_reactive_rebuilds` `tick` performs — so the node's
            // `CrossFade::rebuild` runs (the reduce-motion arm snaps the
            // incoming track to 1.0 and `remove_widget(outgoing)` the SAME
            // settle window) — but STOPS before any layout/paint, so the
            // `CrossFade` PAINT completion poll never runs.
            //
            // This isolation is the band-aid-immune crux (AP#18). The fade path
            // tears the outgoing down via the PAINT completion poll
            // (`is_animating()==false` after `Animated::animate_to`'s internal
            // reduce-motion self-snap → `ctx.queue_drop`). With NO paint, only a
            // swap-time `remove_widget(outgoing)` IN `rebuild` can free the
            // slot. So reverting the reduce-motion arm to the fade path (relying
            // on the self-snap + completion poll) leaves the outgoing resident
            // here — the assertion re-REDs.
            key.set(1);
            runtime.drive_reactive_rebuilds_for_test_support();

            let incoming_id =
                node_child_id(&runtime, node_id).expect("after-swap child must be resident");
            assert_ne!(
                incoming_id, outgoing_id,
                "the swap must mint a NEW incoming child id (genuine subtree swap, \
                 not a same-widget repaint)"
            );

            // Capture the IMMEDIATELY-post-swap is_animating() state (the
            // "immediately after the swap" half of the observable). Asserted
            // AFTER the band-aid-immune residency check below, so the PRIMARY
            // RED is the residency one.
            let animating_after_swap = node_is_animating(&runtime, node_id);

            // ── LOAD-BEARING ASSERTION #1 (band-aid-immune): with NO paint
            //    since the swap, draining the deferred drop queue frees the
            //    OUTGOING subtree — proving the swap `remove_widget`'d it IN
            //    `rebuild` (the SAME settle window), NOT via the paint
            //    completion poll. Residency is governed ONLY by whether the
            //    swap itself requested the outgoing's drop. No band-aid at the
            //    animation-track level (Animated::animate_to self-snapping under
            //    reduce-motion) can free the arena slot WITHOUT a paint — only a
            //    genuine swap-time `remove_widget(outgoing)` can. ─────────────
            runtime.drain_drop_queue_for_test_support();
            let arena_ref = runtime.arena();
            let outgoing_after = arena_ref.get(outgoing_id);
            assert!(
                outgoing_after.is_none(),
                "crossfade reduce-motion: with reduce_motion=true the outgoing \
                 subtree (id {outgoing_id:?}) must be queue_drop'd by the SWAP \
                 itself (in CrossFade::rebuild), the SAME settle window — gone \
                 from the arena after draining the drop queue with NO intervening \
                 paint. It is STILL resident. RED if the swap takes the FADE path \
                 (defers teardown to the PAINT completion poll) because it never \
                 reads reduce_motion to short-circuit to an instant swap."
            );
            // The new incoming subtree must remain resident.
            assert!(
                runtime.arena().get(incoming_id).is_some(),
                "the INCOMING child {incoming_id:?} must remain resident after the \
                 instant swap (only the outgoing subtree is torn down)"
            );

            // ── LOAD-BEARING ASSERTION #2 (corroborating): the node reports
            //    is_animating() == false IMMEDIATELY after the swap (no fade
            //    under reduce-motion). RED if the swap started a fade (it never
            //    read reduce_motion) → animating == true. ────────────────────
            assert!(
                !animating_after_swap,
                "crossfade reduce-motion: with reduce_motion=true the swap must be \
                 INSTANT (snap incoming to 1.0, no fade) → is_animating()==false \
                 immediately after the swap. Got animating=true. RED if the swap \
                 never reads \
                 AccessibilityPreferences::signal().peek().reduce_motion \
                 (the disclosure_group.rs:371-373 idiom), so it starts a fade \
                 regardless."
            );
        });

        // Cleanup for the next test on the shared worker thread.
        openapp_widget::animation::set_reduce_motion_for_test(false);
    });
}
