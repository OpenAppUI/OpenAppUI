//! PROVE-IT — BUG #03 [P1]: CrossFade drops a key change arriving MID-FADE →
//! the node stays stuck on the wrong (stale) child forever.
//!
//! ════════════════════════════════════════════════════════════════════════════
//! # What this asserts (the post-fix, CORRECT behavior)
//!
//! Drive the REAL production node (`crossfade_from` → `CrossFade<K>`) through the
//! REAL drivers (keying `Signal`, `Runtime::tick` rebuild drain, the REAL
//! `Runtime::advance_animations` animation clock) exactly as an app does:
//!
//!   1. Steady state on key **A**.
//!   2. `key.set(B)` + tick → starts the A→B cross-fade (`is_animating()==true`).
//!   3. `advance_animations` PARTWAY through the 300 ms fade (still animating).
//!   4. `key.set(C)` + tick — a key write arriving WHILE the A→B fade is still in
//!      flight. THIS is the trigger: `CrossFade::rebuild` (reactive.rs:1198) does
//!      `if self.is_animating() { return; }` BEFORE updating `prior_key` and
//!      without re-enqueuing. The `root_effect` trigger (reactive.rs:835-848) has
//!      already CONSUMED the C write (the keying signal now holds C), so it will
//!      never re-fire; `prior_key` stays B; the paint completion poll only checks
//!      the outgoing-drop, never the key. So the C rebuild is silently DROPPED.
//!   5. `advance_animations` to fade COMPLETION.
//!
//! Post-fix the finally-visible (incoming) child must correspond to key **C**
//! (the latest write). This witness reads the LIVE incoming child straight out of
//! the production `WidgetArena` and downcasts it to recover the key it was built
//! from, then asserts that key == C.
//!
//! # Predicted origin/main (b2227b214) outcome: RED (assertion failure)
//!
//! On buggy main the mid-fade `is_animating()` early-return swallows the C
//! rebuild: the last subtree the node ever built is **B**, so the live incoming
//! child's recorded key is `B` (== 1), NOT `C` (== 2). The final assertion
//!     assert_eq!(visible_key, C)
//! FAILS with `left: 1, right: 2`. (A secondary assertion that the node is no
//! longer animating after the fade completes is a CONTROL, not the RED point.)
//!
//! # Why this is NOT a tautology / not contorted
//!
//!   * The observable is the REAL arena child + its build key — the exact thing a
//!     user sees on screen — NOT a return value, a trace, or `prior_key` poked
//!     directly. We never call the panicking line or any private internal; the
//!     key changes ride the genuine `Signal` → trigger-effect → tick-drain path.
//!   * The fade is advanced by the REAL `Runtime::advance_animations` driver (the
//!     same one `about_to_wait` calls in production); the in-`rebuild`-minted
//!     tracks are registry-registered because the tick/dispatch drains wrap the
//!     rebuild in `with_animation_scope` (runtime.rs:11225 / 11615), so the fade
//!     genuinely advances + completes — there is no orphaned-track confound.
//!   * Each key builds a DISTINCT `KeyedLeaf` carrying its own key, so "visible
//!     child corresponds to C" is a hard, falsifiable arena fact: a node stuck on
//!     B exposes a `KeyedLeaf{key:1}`; only a node that honored the mid-fade C
//!     write exposes a `KeyedLeaf{key:2}`. A mutant that drops the outgoing the
//!     swap frame, or one that never advances the fade, does not make this pass.
//!
//! # How the fix greens it
//!
//! `CrossFade::rebuild` must not silently swallow a key change that arrives while
//! a fade is in flight: it has to either re-enqueue itself (so the change is
//! applied once the current fade settles) or restart the fade toward the newest
//! key — either way `prior_key` advances to C and a fresh C subtree is built and
//! becomes the visible incoming child. Then `visible_key == C` holds.
//!
//! DO NOT delete / `#[ignore]` / weaken / invert. This is a falsifiable
//! acceptance gate on the production arena observable, not a proxy.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::time::Duration;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_widget::animation::set_reduce_motion_for_test;
use openapp_widget::{
    crossfade_from, CrossFade, LayoutStyle, PaintCtx, Renderable, Runtime,
    StructuralChildPlacement, StructuralPlacement, TaffyStyleContribution, Widget, WidgetArena,
};

// ── `on_main` single-worker serializer (canonical crate template) ─────────────
//
// The `openapp-signals` runtime is main-thread-pinned (`assert_main_thread`); a
// single-worker serializer runs every test body on ONE worker thread so the
// thread-affinity flake (task_7cb0d392) cannot fire. Same shape as
// `behav_cf_lifecycle_real_tick_and_post_complete_hit_test.rs`.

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

const LEAF: Size = Size {
    width: 40.0,
    height: 40.0,
};

// The fade duration the production `CrossFade::rebuild` seeds (reactive.rs:1247).
const FADE_MS: u64 = 300;

// The three keys: A (initial), B (first swap), C (mid-fade swap).
const KEY_A: u64 = 0;
const KEY_B: u64 = 1;
const KEY_C: u64 = 2;

// ── A leaf that REMEMBERS which key built it ──────────────────────────────────
//
// Each `crossfade_from` build call gets `&u64` and constructs a `KeyedLeaf`
// carrying that key. Reading the live incoming child out of the arena and
// downcasting to `KeyedLeaf` recovers the key the *visible* subtree was built
// from — the band-aid-immune "which child is on screen" observable.

struct KeyedLeaf {
    key: u64,
}
impl Renderable for KeyedLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for KeyedLeaf {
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
        "KeyedLeaf"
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
    let node: CrossFade<u64> = crossfade_from(key, |k: &u64| KeyedLeaf { key: *k });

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

/// The CrossFade node's CURRENT (incoming / visible) child id — first entry of
/// its `children()` (the incoming id is surfaced first; the outgoing id, when a
/// fade is in flight, follows it).
fn incoming_child_id(rt: &Runtime, node_id: WidgetId) -> Option<WidgetId> {
    let arena_ref = rt.arena();
    let w = arena_ref.get(node_id)?;
    let node = (w as &dyn ::std::any::Any).downcast_ref::<CrossFade<u64>>()?;
    let mut kids = Vec::new();
    node.children(&mut kids);
    kids.first().copied()
}

/// The KEY the live incoming (visible) child subtree was built from — read by
/// downcasting the real arena child to `KeyedLeaf`. This is the band-aid-immune
/// "which child is on screen" observable.
fn visible_child_key(rt: &Runtime, node_id: WidgetId) -> Option<u64> {
    let incoming = incoming_child_id(rt, node_id)?;
    let arena_ref = rt.arena();
    let w = arena_ref.get(incoming)?;
    let leaf = (w as &dyn ::std::any::Any).downcast_ref::<KeyedLeaf>()?;
    Some(leaf.key)
}

/// Whether the node reports an in-flight fade — the node-agnostic
/// `is_animating()` observable.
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

// ── The witness ───────────────────────────────────────────────────────────────

#[test]
fn prove_03_midfade_key_change_must_not_be_dropped() {
    on_main(|| {
        // A REAL (non-instant) fade must be scheduled, so force reduce_motion OFF
        // (the swap reads it via signal().peek()). Without this the swap
        // could take the instant path and never enter the in-flight window the
        // bug lives in.
        set_reduce_motion_for_test(false);

        let outer = SignalScope::new();
        outer.run(|| {
            // Keying signal lives OUTSIDE `build` (the canonical reactive-node
            // shape). Start on key A.
            let key = Signal::new(KEY_A);
            let (mut rt, mut painter, node_id) = mount(key.clone());

            // Baseline: steady state on A, not animating, visible child == A.
            assert!(
                !node_is_animating(&rt, node_id),
                "setup: before any swap the node must be in steady state \
                 (is_animating() == false)"
            );
            assert_eq!(
                visible_child_key(&rt, node_id),
                Some(KEY_A),
                "setup: the initial visible child must be the one built from key A"
            );

            // ── SWAP 1: A → B — starts the cross-fade ──────────────────────────
            // The genuine path: write the keying Signal, then tick. The trigger
            // effect (re-run inside tick's flush_signals) enqueues the node; the
            // rebuild drain runs CrossFade::rebuild, which builds the B subtree,
            // promotes A → outgoing, and seeds the fade tracks (outgoing 1→0,
            // incoming 0→1). After this the node is animating.
            key.set(KEY_B);
            pump(&mut rt, &mut painter, 1);
            assert!(
                node_is_animating(&rt, node_id),
                "control: immediately after the A→B swap the node must report an \
                 in-flight fade (is_animating() == true)"
            );
            assert_eq!(
                visible_child_key(&rt, node_id),
                Some(KEY_B),
                "control: after the A→B swap the new incoming (visible) child must be \
                 the one built from key B"
            );

            // ── ADVANCE PARTWAY THROUGH THE FADE (still animating) ─────────────
            // Advance the REAL animation clock by less than the 300 ms duration so
            // the A→B fade is STILL in flight when the next key write lands. This
            // is the realistic mid-fade window (e.g. the user clicks a third tab
            // ~100 ms into a 300 ms tab cross-fade).
            let _ = rt.advance_animations(Duration::from_millis(FADE_MS / 3));
            pump(&mut rt, &mut painter, 1);
            assert!(
                node_is_animating(&rt, node_id),
                "control: after advancing only {}ms of the {FADE_MS}ms fade the A→B \
                 fade must STILL be in flight — this is the mid-fade window the bug \
                 lives in",
                FADE_MS / 3
            );

            // ── SWAP 2: B → C — the key write that arrives MID-FADE ────────────
            // THIS is the bug trigger. CrossFade::rebuild (reactive.rs:1198) hits
            // `if self.is_animating() { return; }` BEFORE updating prior_key and
            // without re-enqueuing. The keying signal now holds C, so the
            // root_effect trigger (which fired ONCE for this write and will not
            // fire again) cannot re-drive the rebuild; prior_key stays B; the
            // paint completion poll never re-checks the key. On buggy main the C
            // build is silently DROPPED.
            key.set(KEY_C);
            pump(&mut rt, &mut painter, 1);

            // ── ADVANCE TO FADE COMPLETION + settle ────────────────────────────
            // Drive the REAL animation clock well past the fade so a correctly-
            // registered, ticking fade unambiguously completes, then drain the
            // deferred outgoing drop and settle. Split into sub-ticks (the
            // production about_to_wait cadence) so a single huge delta cannot mask
            // a mid-flight stall.
            for _ in 0..8 {
                let _ = rt.advance_animations(Duration::from_millis(FADE_MS / 2));
                pump(&mut rt, &mut painter, 1);
            }
            rt.drain_drop_queue_for_test_support();
            pump(&mut rt, &mut painter, 2);

            // ── CONTROL: the fade has completed ────────────────────────────────
            // (Not the RED point — just confirms we genuinely reached the settled
            // post-fade state, so the key assertion below is read at steady state,
            // not mid-flight.)
            assert!(
                !node_is_animating(&rt, node_id),
                "control: after advancing the REAL animation clock past the {FADE_MS}ms \
                 fade the node must have settled (is_animating() == false)"
            );

            // ── THE RED POINT: the visible child must correspond to C ──────────
            // The latest committed key is C. Post-fix the finally-visible
            // (incoming) child is the subtree built from C, so its recorded key is
            // C (== 2). On buggy origin/main the mid-fade `is_animating()` early-
            // return swallowed the C rebuild, so the last subtree the node ever
            // built is B, and this reads B (== 1) — the FAILURE that proves the
            // dropped-key bug.
            let visible = visible_child_key(&rt, node_id);
            assert_eq!(
                visible,
                Some(KEY_C),
                "BUG #03 (CrossFade drops a mid-fade key change): after writing the \
                 keying Signal A→B (fade starts), advancing the fade partway, writing \
                 B→C while the fade is in flight, and advancing to completion, the \
                 finally-visible child must correspond to the LATEST key C (== {KEY_C}). \
                 Got {visible:?}. On buggy origin/main CrossFade::rebuild \
                 (reactive.rs:1198) does `if self.is_animating() {{ return; }}` BEFORE \
                 updating prior_key and without re-enqueuing, so the B→C write is \
                 consumed by the trigger effect, dropped by the drain, and the node \
                 stays stuck on the stale child B (== {KEY_B}) indefinitely. FIX: \
                 re-enqueue (or restart toward the newest key) so prior_key advances \
                 to C and the C subtree becomes visible."
            );
        });
    });
}
