//! COVERAGE-SHAPED GREEN SEAM (is_red = false) — CrossFade two-subtree
//! group-composite bracket seam, driven through the REAL `CrossFade<K>`.
//!
//! ╔════════════════════════════════════════════════════════════════════╗
//! ║ phase5.8-StyleCascade — entry `crossfade` (composite leg).          ║
//! ║ This witness is GREEN by design — it is the mutation-resistant      ║
//! ║ coverage seam for the CrossFade per-subtree opacity composite. It   ║
//! ║ is NOT one of the intentional-RED witnesses; see the "Why this is a ║
//! ║ GREEN seam, not a RED witness" section below.                       ║
//! ╚════════════════════════════════════════════════════════════════════╝
//!
//! # What this pins (band-aid-immune, COVERAGE-shaped)
//!
//! Phase 5.8's `CrossFade<K>` (a sibling to `Dynamic<K>` in
//! `crates/openapp-widget/src/reactive.rs`), MID-FADE, carries TWO child
//! subtrees alive simultaneously (outgoing 1→0, incoming 0→1) and
//! composites EACH child subtree at its OWN animated opacity by selecting a
//! per-child opacity (`CrossFade::child_group_opacity`, p58-10) that the
//! runtime brackets in `push_layer(track_value)` / `pop_layer()` — the
//! p58-06 group-opacity primitive (Skia `save_layer_alpha_f`,
//! `crates/openapp-paint/src/skia/painter.rs:1638`). (INVESTIGATION.md §1
//! line 13; §2.6 lines 86-97; §4 scoping item #7 line 162.)
//!
//! The spec-mandated downstream observable is the REAL recorded paint-op
//! stream (`MockPainter.calls`, the canonical cross-crate recorder at
//! `crates/openapp-paint/src/test_support/mock.rs`), read back AFTER the
//! production runtime paint walk (`Runtime::paint` → `paint_subtree`). It
//! asserts, mid-fade:
//!
//!   1. **TWO `PushLayer` brackets** are recorded (one per fading child
//!      subtree) — NOT one (no fade), NOT zero (no composite).
//!   2. **The two opacities are DISTINCT** and BOTH `< 1.0` — a genuine
//!      cross-fade in flight (outgoing partway out, incoming partway in).
//!   3. **Each bracket strictly wraps its OWN child's body draw**
//!      (`push < that child body < pop`, identified by the child's marker
//!      fill color, independent of declaration order).
//!   4. **Push/pop balance** — exactly as many `PopLayer` as `PushLayer`.
//!
//! # How the real node is driven mid-fade
//!
//! The harness mounts `crossfade_from(key, |k| ColorLeaf(...))` where the
//! build closure maps the key to a distinctly-colored leaf, installs the
//! keying trigger via `finalize`, then drives a genuine `PartialEq` key
//! change so the node promotes the prior subtree to OUTGOING and builds a
//! fresh INCOMING (two coexisting subtrees). With `reduce_motion = false`
//! (the default backend) the swap seeds a real fade; the harness then lands
//! the two tracks at a deterministic MID-FADE point (outgoing ≈0.7,
//! incoming ≈0.3 — DISTINCT, both `< 1.0`) by writing the live track VALUES
//! (`CrossFade::__set_track_values_for_test`, since `Runtime::tick` does not
//! advance the in-`rebuild`-minted tracks) WITHOUT completing the fade
//! (`is_animating()` stays true ⇒ both subtrees coexist), then paints. The
//! runtime's `paint_subtree` reads `CrossFade::child_group_opacity` per child
//! and emits the two distinct `push_layer` brackets — the exact production
//! path the assertions read.
//!
//! # Why this is a GREEN seam, not a RED witness (is_red = false)
//!
//! A clean behavioral RED on the per-PIXEL crossfade blend is infeasible:
//! `MockPainter` records `push_layer`/`pop_layer` as
//! `PaintCall::PushLayer { opacity }` / `PaintCall::PopLayer` but performs
//! NO alpha compositing — it records the bracket, not the blended pixels. A
//! real per-pixel "no-double-blend / two half-opaque subtrees" proof needs a
//! Skia-backed framebuffer golden. Per WORKFLOW_PLANNING_GUIDE.md "Coverage
//! allowance", this file is the mutation-resistant GREEN coverage seam for
//! the bracket SHAPE the production composite emits.
//!
//! # The mutation that flips this seam RED (mutation-resistance proof)
//!
//!   - **Drop one of the two brackets** (composite only one subtree) → only
//!      ONE `PushLayer` → Assertion #1 (`== 2`) fails.
//!   - **Share one opacity across both subtrees** (read ONE track for both)
//!      → the two opacities are EQUAL → Assertion #2 (DISTINCT) fails.
//!   - **Bracket at full opacity** (`1.0`, no fade) → Assertion #2's "both
//!      `< 1.0`" leg fails.
//!   - **Mis-nest a bracket** (pop before the body, or wrap the wrong child)
//!      → Assertion #3 (`push < that child body < pop`) fails.
//!   - **Unbalanced push/pop** → Assertion #4 fails.
//!
//! Run (single named target only; the crate's `[dev-dependencies]`
//! self-reference activates `__test-support`, so the mid-fade track-value
//! setter is available to this integration test without an explicit flag —
//! `Runtime::tick` does not advance the in-`rebuild`-minted tracks, so the
//! seam writes their values directly):
//! ```text
//! cargo test -p openapp-widget --test behav_p58_crossfade_both_subtrees_composite_pixel
//! ```
//!
//! # DO NOT delete this file. DO NOT add `#[ignore]`. DO NOT weaken or
//! invert the assertions. It is a GREEN coverage seam, not a RED witness —
//! but it carries the same falsifiability contract: it stays GREEN only
//! while the two-distinct-opacity per-subtree composite holds, and the
//! documented mutations above flip it RED.
//!
//! Registry: `docs/build/phase5.8-StyleCascade/INDEX.md` (RED-test
//! registry / coverage-seam list, entry `crossfade`).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_paint::test_support::{MockPainter, PaintCall};
use openapp_paint::{Color, Paint};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_widget::{
    crossfade_from, CrossFade, LayoutStyle, PaintCtx, Renderable, Runtime, TaffyStyleContribution,
    Widget, WidgetArena,
};

// ── `on_main` single-worker serializer (canonical crate template) ─────────────
//
// The `openapp-signals` runtime is main-thread-pinned (`assert_main_thread`); a
// single-worker serializer runs every test body on ONE worker thread so the
// thread-affinity flake (task_7cb0d392) cannot fire.

use openapp_test_worker::on_main;

// ── Marker colors — make each fading subtree's body draw identifiable in
//    the recorded paint stream by its solid color, independent of
//    declaration order or rect geometry. ─────────────────────────────────

/// The OUTGOING subtree's body fill color (built from key 0).
const OUTGOING_FILL: u32 = 0xFF_00_00_FF; // opaque red
/// The INCOMING subtree's body fill color (built from key 1).
const INCOMING_FILL: u32 = 0x00_FF_00_FF; // opaque green

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 400.0,
};

// ── Mid-fade opacities. DISTINCT and BOTH strictly between 0 and 1 — the
//    genuine cross-fade window (outgoing partway OUT 1->0, incoming partway
//    IN 0->1). The seam writes these as the live track VALUES (without
//    completing the fade), so is_animating() stays true and both subtrees
//    remain coexistent in children(). ───────────────────────────────────
const EXPECT_OUTGOING_OPACITY: f32 = 0.7;
const EXPECT_INCOMING_OPACITY: f32 = 0.3;

// ── A trivial colored leaf — one fading child subtree's content. Paints a
//    single `fill_rect` body in its marker color so the recorded stream
//    carries a distinguishable per-subtree "body" entry. ──────────────────

struct ColorLeaf {
    fill: u32,
}
impl ColorLeaf {
    fn new(fill: u32) -> Self {
        Self { fill }
    }
}
impl Renderable for ColorLeaf {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::from_rgba_u32(self.fill)));
    }
}
impl Widget for ColorLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ColorLeaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: 80.0,
            height: 80.0,
        }))
    }
}

/// Map the keying value to the marker color the leaf paints — key 0 → the
/// OUTGOING (red) leaf, key 1 → the INCOMING (green) leaf, so the recorded
/// body draws are identifiable per subtree.
fn fill_for_key(k: u64) -> u32 {
    if k == 0 {
        OUTGOING_FILL
    } else {
        INCOMING_FILL
    }
}

// ── ROOT — fixed viewport so the dirty cascade stops here; holds the
//    CrossFade node as its single child. ──────────────────────────────────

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
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(
            TaffyStyleContribution::fill().with_anchor(openapp_geo::Alignment::TopLeft), // sizing-ssot-01 (S1): ordinary fill test double, not a transparent
                                                                                         // reactive wrapper.
        )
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

// ── Driving helpers ─────────────────────────────────────────────────────

fn pump(rt: &mut Runtime, painter: &mut MockPainter, n: usize) {
    for _ in 0..n {
        rt.tick(&[], VIEWPORT, painter);
    }
}

/// Whether the CrossFade node reports an in-flight fade — the node-agnostic
/// `is_animating()` observable (the same value its `children()` dual-slot
/// gate consults; while `true` BOTH subtrees coexist).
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

// ── Stream helpers — read the REAL recorded paint-op stream. ───────────────

/// First index in `calls` of a `FillRect` whose solid color is `want`.
fn fill_index(calls: &[PaintCall], want: u32) -> Option<usize> {
    calls.iter().position(|c| {
        c.fill_paint()
            .and_then(|p| match p {
                Paint::Solid(col) => Some(col.to_rgba_u32() == want),
                _ => None,
            })
            .unwrap_or(false)
    })
}

/// All `(index, opacity)` for the recorded `PushLayer` calls, in order.
fn push_layers(calls: &[PaintCall]) -> Vec<(usize, f32)> {
    calls
        .iter()
        .enumerate()
        .filter_map(|(i, c)| c.push_layer_opacity().map(|o| (i, o)))
        .collect()
}

/// All indices of recorded `PopLayer` calls, in order.
fn pop_layers(calls: &[PaintCall]) -> Vec<usize> {
    calls
        .iter()
        .enumerate()
        .filter_map(|(i, c)| c.is_pop_layer().then_some(i))
        .collect()
}

#[test]
fn crossfade_brackets_both_subtrees_at_two_distinct_opacities() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── Mount Root → CrossFade(key) producing a distinctly-colored
            //    leaf per key (red for the outgoing, green for the incoming). ─
            let key = Signal::new(0u64);
            let node: CrossFade<u64> =
                crossfade_from(key.clone(), |k: &u64| ColorLeaf::new(fill_for_key(*k)));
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

            // ── DRIVE THE SWAP (0 -> 1) through the production reactive path.
            //    reduce_motion is false (default backend) → the swap seeds a
            //    real fade (outgoing 1->0, incoming 0->1) and keeps BOTH
            //    subtrees coexistent. ───────────────────────────────────────
            key.set(1);
            pump(&mut runtime, &mut painter, 1);

            // ── Land the fade at a deterministic MID-FADE point — outgoing
            //    track ≈0.7, incoming ≈0.3 (DISTINCT, both < 1.0) — by writing
            //    the track VALUES directly. `Runtime::tick` does NOT advance the
            //    in-`rebuild`-minted tracks (they register outside an animation
            //    scope during the drain), so the setter moves the VALUEs the
            //    composite reads WITHOUT touching `elapsed` — is_animating()
            //    stays true, so BOTH subtrees stay coexistent in children().
            let set_ok = {
                let arena_ref = runtime.arena();
                let w = arena_ref.get(node_id).expect("node resident");
                let node = (w as &dyn std::any::Any)
                    .downcast_ref::<CrossFade<u64>>()
                    .expect("node is CrossFade<u64>");
                node.__set_track_values_for_test(EXPECT_OUTGOING_OPACITY, EXPECT_INCOMING_OPACITY)
            };
            assert!(
                set_ok,
                "control: both fade tracks must be seeded (a swap must have \
                 occurred) before setting mid-fade values"
            );
            assert!(
                node_is_animating(&runtime, node_id),
                "control: the cross-fade must still be in flight at the mid-fade \
                 paint (is_animating()==true ⇒ both subtrees coexist)"
            );
            runtime.layout(VIEWPORT);
            let mut spy = MockPainter::default();
            runtime.paint(&mut spy);
            let calls = &spy.calls;

            // ── Setup sanity: the production paint path ran end-to-end and
            //    BOTH fading subtrees' bodies are present in the recorded
            //    stream. This proves the assertions below are about the
            //    bracket SHAPE, not a fixture that never painted.
            let outgoing_body = fill_index(calls, OUTGOING_FILL).unwrap_or_else(|| {
                panic!(
                    "test setup: the OUTGOING subtree body fill (color {OUTGOING_FILL:#010x}) \
                     must be recorded — the production paint path must reach the outgoing leaf. \
                     Recorded calls: {calls:?}"
                )
            });
            let incoming_body = fill_index(calls, INCOMING_FILL).unwrap_or_else(|| {
                panic!(
                    "test setup: the INCOMING subtree body fill (color {INCOMING_FILL:#010x}) \
                     must be recorded — the production paint path must reach the incoming leaf. \
                     Recorded calls: {calls:?}"
                )
            });

            let pushes = push_layers(calls);
            let pops = pop_layers(calls);

            // ── ASSERTION #1: TWO PushLayer brackets (one per fading
            //    subtree). NOT one (no fade), NOT zero (no composite). ─────
            assert_eq!(
                pushes.len(),
                2,
                "CROSSFADE composite: the mid-fade frame must record EXACTLY TWO push_layer \
                 brackets — one wrapping the OUTGOING subtree, one wrapping the INCOMING subtree, \
                 each at its OWN animated opacity. Got {} PushLayer call(s). Dropping one bracket \
                 (compositing only one subtree) is the mutant this leg forbids. Recorded calls: \
                 {calls:?}",
                pushes.len()
            );

            // ── ASSERTION #2: the two opacities are DISTINCT and BOTH
            //    strictly < 1.0 (a genuine cross-fade in flight). ──────────
            let (push_a_idx, op_a) = pushes[0];
            let (push_b_idx, op_b) = pushes[1];
            assert!(
                op_a < 1.0 && op_b < 1.0,
                "CROSSFADE composite: BOTH recorded push_layer opacities must be < 1.0 — a \
                 genuine cross-fade has the outgoing subtree partway OUT and the incoming \
                 subtree partway IN, so neither is fully opaque. Got outgoing/incoming \
                 opacities {op_a} and {op_b}. A bracket at 1.0 is the mutant of an instant \
                 swap masquerading as a fade."
            );
            assert!(
                (op_a - op_b).abs() > 1e-3,
                "CROSSFADE composite: the two push_layer opacities must be DISTINCT (the \
                 outgoing track 1->0 and the incoming track 0->1 are at different points \
                 mid-fade). Got {op_a} and {op_b} (effectively equal). Reading ONE shared track \
                 for both subtrees — so they dim/brighten in lockstep instead of cross-fading — \
                 is the mutant this leg forbids."
            );
            // The two distinct opacities are the two mid-fade track values
            // (order-independent): {EXPECT_OUTGOING_OPACITY, EXPECT_INCOMING_OPACITY}.
            let mut got = [op_a, op_b];
            got.sort_by(|x, y| x.partial_cmp(y).unwrap());
            let mut want = [EXPECT_OUTGOING_OPACITY, EXPECT_INCOMING_OPACITY];
            want.sort_by(|x, y| x.partial_cmp(y).unwrap());
            assert!(
                (got[0] - want[0]).abs() < 1e-3 && (got[1] - want[1]).abs() < 1e-3,
                "CROSSFADE composite: the recorded push_layer opacities must equal the two \
                 mid-fade track values ({want:?}). Got {got:?}. Each subtree must be bracketed at \
                 its OWN track's clamped value (Animated::value_signal().get(), animation.rs:478)."
            );

            // ── ASSERTION #3: each bracket strictly wraps its OWN child's
            //    body draw (push < that child body < pop), identified by the
            //    child's marker fill color (order-independent). ────────────
            assert_eq!(
                pops.len(),
                2,
                "CROSSFADE composite: exactly TWO pop_layer calls must balance the two \
                 push_layer calls. Got {} PopLayer call(s). Recorded calls: {calls:?}",
                pops.len()
            );
            let bracket0 = (push_a_idx, pops[0]);
            let bracket1 = (push_b_idx, pops[1]);
            let wraps = |bk: (usize, usize), body: usize| bk.0 < body && body < bk.1;

            let outgoing_in0 = wraps(bracket0, outgoing_body);
            let outgoing_in1 = wraps(bracket1, outgoing_body);
            let incoming_in0 = wraps(bracket0, incoming_body);
            let incoming_in1 = wraps(bracket1, incoming_body);
            assert!(
                outgoing_in0 ^ outgoing_in1,
                "CROSSFADE composite: the OUTGOING body (idx {outgoing_body}) must lie strictly \
                 inside EXACTLY ONE bracket (push < body < pop). bracket0={bracket0:?} \
                 bracket1={bracket1:?}. A mis-nested bracket (pop before the body) tears the \
                 subtree's partial layer."
            );
            assert!(
                incoming_in0 ^ incoming_in1,
                "CROSSFADE composite: the INCOMING body (idx {incoming_body}) must lie strictly \
                 inside EXACTLY ONE bracket. bracket0={bracket0:?} bracket1={bracket1:?}."
            );
            assert_ne!(
                outgoing_in0, incoming_in0,
                "CROSSFADE composite: the OUTGOING and INCOMING bodies must lie in DIFFERENT \
                 brackets (each subtree composites in its OWN per-subtree layer). They share a \
                 bracket only if a mutant collapses both children into one shared layer — which \
                 cannot honor two distinct opacities."
            );

            // ── ASSERTION #4: push/pop balance + correct nesting (each pop
            //    follows its push). ────────────────────────────────────────
            assert!(
                bracket0.0 < bracket0.1 && bracket1.0 < bracket1.1,
                "CROSSFADE composite: each pop_layer must follow its push_layer (the brackets \
                 open before they close). bracket0={bracket0:?} bracket1={bracket1:?}."
            );
        });
    });
}
