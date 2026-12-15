//! INTENTIONAL RED — EXPECTED TO FAIL until phase5.8-StyleCascade <CrossFade card>.
//!
//! # What this pins (band-aid-immune)
//!
//! Phase 5.8 (Unified ComputedStyle Cascade + Group-Opacity / CrossFade)
//! specifies a NEW reactive node `CrossFade<K>` — a sibling to `Dynamic<K>` in
//! `crates/openapp-widget/src/reactive.rs` — that carries TWO child subtrees
//! ALIVE SIMULTANEOUSLY during a cross-fade and DEFERS teardown of the OUTGOING
//! subtree until the fade completes. (INVESTIGATION.md §2.6 lines 86-97; scoping
//! item #7 line 162.)
//!
//! The spec-mandated, leak-immune observable this witness asserts on the REAL
//! arena registry — the SAME slot map `remove_widget_now` mutates — across a
//! single key swap:
//!
//!   1. **COEXISTENCE DURING FADE.** Immediately after a key swap on the keying
//!      `Signal`, while the fade is in flight (`fade.is_animating() == true`),
//!      the OUTGOING child subtree's `WidgetId` must STILL be resident:
//!      `rt.arena().get(outgoing_id).is_some()`. The outgoing slot is alive so
//!      `remove_widget_now`'s descendant walk (which discovers teardown targets
//!      by walking `children()`, `runtime.rs:9026`) can still reach its Taffy /
//!      AX / signal-subscription slots when teardown is eventually issued.
//!
//!   2. **ABSENCE AFTER FADE.** Once the fade COMPLETES (`is_animating() ==
//!      false`), the node issues `ctx.queue_drop(outgoing_id)`
//!      (`paint.rs:340-344`); the genuine teardown drains at next-tick top
//!      (`runtime.rs:8430-8433` → `remove_widget_now`, `runtime.rs:9015-9031`).
//!      After `drain_drop_queue_for_test_support()` + a settle pump the outgoing
//!      id must be GONE: `rt.arena().get(outgoing_id).is_none()`.
//!
//! This mirrors `phase1_no_leak_through_dynamic.rs`'s `arena()`/`len()` spy: the
//! observable is REAL arena-slot residency (`WidgetArena::get`, `arena.rs:1292`),
//! NOT a return value, a trace, or a `NextWake` proxy. Assertion (1) forbids a
//! mutant that drops the outgoing subtree the swap frame (no coexistence
//! window); assertion (2) forbids a mutant that keeps the outgoing subtree
//! resident forever (the deferred `queue_drop` never fires → permanent leak).
//! Together they pin the exact CrossFade contract: alive DURING the fade, gone
//! AFTER it.
//!
//! # Why this is RED today (the genuine gap)
//!
//! `CrossFade` does NOT exist — a workspace grep for `CrossFade`/`cross_fade`/
//! `crossfade` over `crates/` returns only the unrelated
//! `openapp-style/src/accessibility.rs:51` doc mention. The CLOSEST node that
//! ships today is `Dynamic<K>` (`crates/openapp-widget/src/reactive.rs:241`),
//! and a plain `Dynamic` STRUCTURALLY CANNOT satisfy assertion (1): its
//! `rebuild` (`reactive.rs:480-565`) does an EAGER atomic flip — step 3
//! (`reactive.rs:503-504`) `std::mem::take`s `child_ids` and installs ONLY the
//! new id, then step 4 (`reactive.rs:539-542`) immediately calls
//! `remove_widget(outgoing_id)` the SAME frame the key changes. There is NO
//! coexistence window; the outgoing id is queued for teardown the swap frame, so
//! `arena().get(outgoing_id)` returns `None` (after the next drain) while a fade
//! would still be in flight.
//!
//! This witness drives the CURRENT production node (`dynamic` → `Dynamic`)
//! — the node CrossFade is specified to be built ON / replace — and establishes
//! a genuine fade-in-flight window with the REAL `Animated<f32>` primitive
//! CrossFade owns (`animation.rs:452`, the disclosure_group idiom at
//! `disclosure_group.rs:470-490` / the `is_animating()` guard at
//! `disclosure_group.rs:484`). Assertion (1) FAILS at the genuine downstream
//! arena check — NOT a compile error, NOT a setup error, NOT a proxy — because
//! `Dynamic` has already evicted the outgoing id. That failure IS the gap: there
//! is no node today that keeps the outgoing subtree alive across a fade.
//!
//! # How the wiring greens it (greenability trace)
//!
//! The phase5.8 CrossFade card lands a `struct CrossFade<K>` in `reactive.rs`
//! that REUSES `Dynamic`'s lifecycle primitives (`build_child`'s per-child
//! `SignalScope` mint via `insert_dyn`, `reactive.rs:369-375`; the deferred
//! `remove_widget` teardown). On a key swap it PROMOTES the current incoming →
//! outgoing and builds a fresh incoming, but — unlike `Dynamic` — it returns
//! BOTH ids from `Widget::children()` (`widget.rs:97`) while
//! `is_animating() == true`, deferring the outgoing `ctx.queue_drop` until the
//! fade completes (`is_animating() == false`). At that point the next-tick drain
//! (`runtime.rs:8430-8433`) runs `remove_widget_now` and the outgoing slot is
//! freed. With CrossFade as the driven node, assertion (1) holds (outgoing
//! resident during fade) AND assertion (2) holds (outgoing gone after fade).
//!
//! When the card lands, the execution phase rewires THIS witness's driven node
//! from `dynamic`/`Dynamic` to the CrossFade constructor (the witness body
//! gains a one-line node-and-downcast swap; the OBSERVABLE — arena residency
//! across the fade — is unchanged and band-aid-immune). The assertion is on the
//! production arena registry, not on which node type wrote it.
//!
//! # AP#18 revert-replay
//!
//! Once CrossFade lands and greens this witness: revert the completion-gated
//! `ctx.queue_drop(outgoing_id)` (the "issue the drop at `is_animating()==false`"
//! line) → the outgoing subtree NEVER tears down → `arena().get(outgoing_id)`
//! stays `Some` forever (the arena never returns to baseline) → assertion (2)
//! re-REDs. Conversely, revert the deferred-teardown / dual-`children()`
//! behavior back to `Dynamic`'s eager flip → the outgoing id is evicted the swap
//! frame → assertion (1) re-REDs. Both directions re-RED — the witness is a
//! falsifiable acceptance gate on the genuine coexistence-then-teardown
//! observable, not a proxy.
//!
//! # DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken or invert
//! the assertions. Its RED status is INTENTIONAL and is the entire mechanism — it
//! is NOT a CI failure to be "fixed" by editing the test. Green it ONLY by
//! landing the real CrossFade production wiring the card specifies.
//!
//! Registry: `docs/build/phase5.8-StyleCascade/INDEX.md` (RED-test registry).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_widget::{
    crossfade_from, CrossFade, LayoutStyle, PaintCtx, Renderable, Runtime,
    StructuralChildPlacement, StructuralPlacement, TaffyStyleContribution, Widget, WidgetArena,
};

// ── `on_main` single-worker serializer (canonical crate template) ─────────────
//
// The `openapp-signals` runtime is main-thread-pinned (`assert_main_thread`); a
// single-worker serializer runs every test body on ONE worker thread so the
// thread-affinity flake (task_7cb0d392) cannot fire. Same shape as
// `phase1_no_leak_through_dynamic.rs` / `phase1_dynamic_four_state_pixel.rs`.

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

// ── A trivial leaf the `Dynamic`/CrossFade builds per key ─────────────────────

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
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 40.0,
            height: 40.0,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Leaf"
    }
}

// ── Root that places the swap node at PANEL_RECT (mirrors the four-state
//    pixel witness's structural-placement scaffold). ───────────────────────────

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

/// Mount the swap node (`crossfade_from`/`CrossFade` — the phase5.8 node this
/// witness drives) keyed on `key` under a Root at PANEL_RECT, finalize its
/// trigger, settle the first build, and return `(runtime, painter, node_id)`.
///
/// The arena-residency OBSERVABLE the test asserts (outgoing resident DURING the
/// fade, gone AFTER) is band-aid-immune: it reads the production `WidgetArena`
/// slot map, not which node type wrote it. (Before p58-09 this drove
/// `dynamic`/`Dynamic`, which FAILED Assertion 1 — its eager flip evicted
/// the outgoing id the swap frame.)
fn mount(key: Signal<u64>) -> (Runtime, MockPainter, WidgetId) {
    let node: CrossFade<u64> = crossfade_from(key, |_k: &u64| Leaf);

    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).expect("nz")));
    let root = Root::new(Box::new(node) as Box<dyn Widget>);
    let (root_id, _) = rt.arena_mut().insert_dyn(Box::new(root) as Box<dyn Widget>);
    rt.set_root(root_id);

    // The swap node is the Root's single child.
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

/// The swap node's CURRENT (incoming / visible) child id — the first entry of its
/// `children()` (the incoming id is surfaced first; the outgoing id, when a fade
/// is in flight, follows it).
fn swap_node_child_id(rt: &Runtime, node_id: WidgetId) -> Option<WidgetId> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id)?;
    let node = (w as &dyn ::std::any::Any).downcast_ref::<CrossFade<u64>>()?;
    let mut kids = Vec::new();
    node.children(&mut kids);
    kids.first().copied()
}

/// Whether the CrossFade node reports an in-flight fade — the node-agnostic
/// `is_animating()` observable (the same value its `children()` dual-slot gate +
/// its completion poll consult). The node SEEDS its fade tracks on the key swap,
/// so this is `true` immediately after the swap and stays `true` until the
/// outgoing track is driven to completion (see `complete_node_fade`).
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

/// Drive the node's OUTGOING fade track to completion (snap to 0.0 ⇒
/// `is_animating()` flips `false`). `Runtime::tick` does NOT advance animations
/// (that is `Runtime::advance_animations`, driven by `about_to_wait` in
/// production), so the witness completes the node's own track here — the harness
/// stand-in for the production animation tick. After this, the next paint's
/// completion poll issues the deferred `ctx.queue_drop(outgoing_id)`.
fn complete_node_fade(rt: &Runtime, node_id: WidgetId) {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id).expect("node resident");
    let node = (w as &dyn ::std::any::Any)
        .downcast_ref::<CrossFade<u64>>()
        .expect("node is CrossFade<u64>");
    assert!(
        node.__snap_outgoing_track_to_for_test(0.0),
        "the outgoing fade track must be seeded (a swap must have occurred) before completing it"
    );
}

// ── The witness ───────────────────────────────────────────────────────────────

#[test]
fn behav_p58_crossfade_outgoing_dropped_after_fade() {
    on_main(|| {
        let outer = SignalScope::new();
        outer.run(|| {
            // Keying signal lives OUTSIDE `build` (the canonical reactive-node
            // shape). Start at 0; swap to 1 to drive a single genuine key change.
            let key = Signal::new(0u64);
            let (mut rt, mut painter, node_id) = mount(key.clone());

            // The OUTGOING child id — the subtree alive before the swap. This is
            // the id whose arena residency the witness tracks across the fade.
            let outgoing_id =
                swap_node_child_id(&rt, node_id).expect("baseline child must be resident");
            assert!(
                rt.arena().get(outgoing_id).is_some(),
                "setup sanity: baseline (outgoing) child {outgoing_id:?} must be resident \
                 in the arena before the swap"
            );

            // ── THE SWAP ──────────────────────────────────────────────────────
            // A genuine `PartialEq` key change (0 -> 1) drives the swap node's
            // rebuild. Pump a couple frames so the rebuild + any deferred drain
            // run. The NEW child is now the live one; `outgoing_id` is the prior.
            // The node SEEDS its two fade tracks (outgoing 1->0, incoming 0->1)
            // on the swap, so after `rebuild` the node `is_animating() == true` —
            // the coexistence window. (Default backend reports `reduce_motion ==
            // false`, so the seed `animate_to` schedules a real interpolation;
            // `Runtime::tick` does not advance it, so it stays in flight until the
            // witness completes it via `complete_node_fade` below.)
            key.set(1);
            pump(&mut rt, &mut painter, 2);

            let incoming_id =
                swap_node_child_id(&rt, node_id).expect("after-swap child must be resident");
            assert_ne!(
                incoming_id, outgoing_id,
                "the swap must mint a NEW child id (genuine subtree swap, not a \
                 same-widget repaint)"
            );

            // ── ASSERTION 1: COEXISTENCE DURING FADE (the gap) ────────────────
            // While the fade is STILL in flight, the OUTGOING subtree must remain
            // resident in the arena — the dual-children coexistence window. A
            // plain `Dynamic` FAILS HERE: its eager atomic flip + same-frame
            // `remove_widget` (reactive.rs:503-504, 539-542) evicted the outgoing
            // id the swap frame, so `arena().get(outgoing_id)` is already `None`.
            // CrossFade keeps the outgoing id in `children()` until the fade
            // completes, so `remove_widget_now`'s `children()` walk
            // (runtime.rs:9026) can still reach all its slots when teardown is
            // eventually issued.
            assert!(
                node_is_animating(&rt, node_id),
                "control: the node's fade must still be in flight at the coexistence check"
            );
            assert!(
                rt.arena().get(outgoing_id).is_some(),
                "CROSSFADE COEXISTENCE: while the fade is in flight \
                 (is_animating()==true), the OUTGOING child {outgoing_id:?} must STILL \
                 be resident in rt.arena() so its descendant subtree (Taffy/AX/signal \
                 slots) survives until deferred teardown. A plain `Dynamic` evicts it \
                 the swap frame (eager flip + same-frame remove_widget, \
                 reactive.rs:503-504/539-542) — only a `CrossFade<K>` keeps both \
                 child ids alive during the fade. This is the phase5.8 gap."
            );

            // ── COMPLETE THE FADE ─────────────────────────────────────────────
            // Drive the node's OUTGOING fade track to completion: `snap_to` sets
            // `elapsed == duration` ⇒ the node's `is_animating() == false`. At
            // completion the CrossFade node's paint poll issues
            // `ctx.queue_drop(outgoing_id)` (paint.rs:340-344); the genuine
            // teardown drains at next-tick top (runtime.rs:8430-8433 ->
            // remove_widget_now). Drain + settle so the deferred removal lands.
            complete_node_fade(&rt, node_id);
            assert!(
                !node_is_animating(&rt, node_id),
                "control: the node's fade must be complete (is_animating()==false) before the \
                 absence check"
            );
            // Pump once so the completion-frame `queue_drop` is issued, then drain
            // + settle so the deferred `remove_widget_now` actually runs.
            pump(&mut rt, &mut painter, 1);
            rt.drain_drop_queue_for_test_support();
            pump(&mut rt, &mut painter, 2);

            // ── ASSERTION 2: ABSENCE AFTER FADE ───────────────────────────────
            // Once the fade has completed and the drop drained, the outgoing id
            // must be GONE from the arena. This forbids the opposite mutant — a
            // node that keeps the outgoing subtree resident forever (the
            // completion-gated queue_drop never fires ⇒ permanent leak). The
            // incoming subtree must remain.
            assert!(
                rt.arena().get(outgoing_id).is_none(),
                "CROSSFADE TEARDOWN: after the fade completes (is_animating()==false) \
                 + drain, the OUTGOING child {outgoing_id:?} must be ABSENT from \
                 rt.arena() — the completion-gated ctx.queue_drop(outgoing_id) \
                 (paint.rs:340-344) must have run via the next-tick drain \
                 (runtime.rs:8430-8433 -> remove_widget_now). A node that never \
                 issues the drop leaks the outgoing subtree forever (arena never \
                 returns to baseline)."
            );
            assert!(
                rt.arena().get(incoming_id).is_some(),
                "the INCOMING child {incoming_id:?} must remain resident after the fade \
                 (only the outgoing subtree is torn down)"
            );
        });
    });
}
