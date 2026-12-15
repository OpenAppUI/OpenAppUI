//! INTENTIONAL RED — Phase 4.11 AP#15 paint-viewport-cull diagnostic (lands
//! on the branch RED by design; un-`#[ignore]`'d).
//!
//! EXPECTED TO FAIL until **Phase 4.11 card P4.11.24** (SceneView paint
//! viewport cull) lands. It pins the §10.3 SceneView paint gap: the inline
//! node-paint loop walks EVERY scene node with no viewport-cull predicate,
//! so an off-viewport node's `paint()` body still runs and emits its draw
//! calls. ARCHITECTURE.md §10.3 (the `Renderable::paint` algorithm,
//! `docs/ARCHITECTURE.md:4246-4251`) mandates **step 3 — "Cull nodes whose
//! bounds don't intersect viewport"** BEFORE "Paint each surviving node via
//! painter."
//!
//! DO NOT "fix" this by deleting it, `#[ignore]`-ing it, or relaxing the
//! ship-gate assertion — it is a TRACKED intentional RED witnessing
//! `docs/architectural_debt.md` Entry 24 (SceneView paint viewport CULL —
//! §10.3 / INV11 second half; carved out of Entry 11's open half in commit
//! `4d2319c`). It flips GREEN ONLY when the production cull wiring genuinely
//! lands. Registry: `docs/build/phase4.11/INDEX.md` § Cards (P4.11.24) and
//! `docs/build/phase4.11/p4-11-24-sceneview-paint-viewport-cull.md`.
//!
//! # The gap (paint viewport cull — Entry 24)
//!
//! `crates/openapp-scene/src/scene_view.rs:359-401` is the SceneView
//! `Renderable::paint` body. After refreshing the z-sort cache (`:367`) it
//! reads the viewport (`:368`) and then walks the z-sorted node permutation
//! with NO intersection test:
//!
//! ```ignore
//! for &i in cache.iter() {                       // scene_view.rs:371
//!     if let Some(node) = nodes.get(i) {
//!         let node_bounds = node.scene_bounds();  // :373
//!         // ... compose viewport · node_transform onto the painter ...
//!         node.paint(ctx, node_bounds);           // :393 — UNCONDITIONAL
//!     }
//! }
//! ```
//!
//! Every node's `paint()` body runs regardless of whether its bounds lie on
//! or off the viewport. The documented step 3 (`docs/ARCHITECTURE.md:4248`,
//! "Cull nodes whose bounds don't intersect viewport") is absent — there is
//! no `viewport.intersects(node_bounds)`-style gate guarding the
//! `node.paint(ctx, node_bounds)` call at `:393`. A separate SOURCE-PRESENCE
//! guard
//! (`crates/openapp-scene/tests/spec_red_arch_s10_scene_1.rs::sceneview_paint_culls_offscreen_nodes`)
//! already pins the *textual* absence of an `intersect` token in the paint
//! body; THIS witness is its BEHAVIORAL companion — it drives the paint body
//! and observes the genuine downstream draw-call effect, so a band-aid that
//! merely inserts the word `intersect` without actually suppressing the
//! off-viewport node's paint cannot green it.
//!
//! # Why this drives the INLINE loop directly (NOT through `Runtime::paint`)
//!
//! A probe established (and this header records for the maker) that the
//! cull gap at `:371` is on the **direct `SceneView::paint`** code path.
//! HISTORICAL NOTE: at probe time SceneView had a two-shape design whose
//! `register_children` DRAINED the inline `Vec<N>` into the arena, and the
//! runtime's `paint_subtree` painted drained nodes at their runtime-assigned
//! child rects (NOT `scene_bounds`, no viewport, no z-order) — the probe
//! recorded exactly that. The drain shape was since COLLAPSED (canvas
//! contract: `register_children` is a no-op; the inline buffer is the sole
//! node store), so the inline loop is now THE scene paint path in every
//! lifecycle state — which only STRENGTHENS this witness's choice to drive
//! `SceneView::paint` directly via a constructed `PaintCtx`.
//!
//! `PaintCtx::new` takes `&ComputedStyle` (from `openapp-style`), so this
//! test crate carries `openapp-style` as a TEST-ONLY dev-dependency. No
//! production `openapp-scene → openapp-style` edge is added: production
//! `SceneView::paint` receives its `ComputedStyle` from the runtime-supplied
//! `PaintCtx`, never by depending on `openapp-style` directly.
//!
//! # The observable (band-aid-immune — Entry-19 ClipRecorder pattern)
//!
//! A LOCAL recording `Painter` (`TagRecorder`, openapp-paint only — no
//! shared MockPainter) records every `fill_rect` COLOR TAG it receives. Each
//! `TagNode` paints a uniquely-colored `fill_rect` in its OWN `paint()`
//! body as its "I painted" marker. The recorder reports which tags fired.
//! This observes the REAL `fill_rect` emitted by the node's own paint body —
//! NOT a return-value, NextWake, or trace proxy. The `SceneView::paint`
//! body has NO return value to read; the only way the off-viewport node's
//! tag stays out of the recorder is for its `paint()` body to never run.
//!
//! Three nodes, all under the IDENTITY viewport (so screen-space == scene
//! space) of a `200×200` paint rect:
//!   - IN node   — bounds `(10,10,20,20)`, fully inside the viewport →
//!     `IN_TAG`. MUST paint.
//!   - OFF node  — bounds `(5000,5000,20,20)`, far outside the viewport →
//!     `OFF_TAG`. MUST be culled (its paint body never runs).
//!   - STRADDLE node — bounds `(190,190,20,20)`, extends to `(210,210)` so it
//!     straddles the viewport's right/bottom edge (its CENTROID
//!     `(200,200)` is OUTSIDE) → `STRADDLE_TAG`. MUST paint: an
//!     AABB-intersect cull keeps a partially-overlapping node; a
//!     too-aggressive centroid-only cull would WRONGLY drop it.
//!
//! Assertions:
//!   (a) `IN_TAG` PRESENT — the in-viewport node painted (sanity: the loop
//!       ran at all; a setup failure that painted nothing would trip here,
//!       NOT the cull assertion).
//!   (b) `OFF_TAG` ABSENT — the off-viewport node's paint body was culled.
//!       **This is the load-bearing RED assertion** (today the unconditional
//!       loop paints it → tag PRESENT → this FAILS).
//!   (c) `STRADDLE_TAG` PRESENT — the partial-overlap node survives the cull
//!       (pins the cull to AABB-intersect, defeating a centroid-only false
//!       green).
//!
//! # Why this COMPILES today and FAILS today, GREENs only on the real fix
//!
//! Every symbol used here exists on the public surface now: `SceneView::
//! with_nodes` / `node_count`, the `SceneNode` extension trait, `PaintCtx::
//! new` (the `#[doc(hidden)]` runtime/test construction path —
//! `&mut dyn Painter`, `&ComputedStyle`, `scale_factor`, `WidgetId`,
//! `&WidgetArena`), `ComputedStyle::root_default`, and `Renderable::paint`.
//! Only the viewport-cull gate inside the paint loop is absent.
//!
//! The witness drives the production `SceneView::paint` with the three
//! nodes above and asserts the GENUINE downstream effect: the off-viewport
//! node's own `fill_rect(OFF_TAG)` NEVER reaches the recorder. Today the
//! unconditional loop at `:371-396` paints every node, so `OFF_TAG` IS
//! recorded → assertion (b) FAILS (a runtime assertion failure, never a
//! build error). When P4.11.24 inserts the AABB-intersect cull —
//! `if viewport_screen_rect.intersects(node_screen_bounds) { node.paint(..) }`
//! — guarding the `node.paint(ctx, node_bounds)` call at `:393`, the
//! off-viewport node's body never runs → `OFF_TAG` never reaches the
//! recorder → assertion (b) GREENs, while (a)/(c) stay green (in + straddle
//! still paint).
//!
//! **Band-aid-immune:** the recorder observes the REAL `fill_rect` color the
//! node's own paint body emits — not SceneView's return value (it has none),
//! not a NextWake/trace flag. No return-value/trace tweak can remove
//! `OFF_TAG` from the recorder; only genuinely guarding the `node.paint`
//! call with a real intersection test does. The STRADDLE companion blocks
//! the lazy "cull everything whose centroid is off-viewport" shortcut.
//!
//! # AP#18 revert-replay arm
//!
//! Revert-replay: wrap the `node.paint(ctx, node_bounds)` call at
//! `scene_view.rs:393` in an AABB-intersect gate against the viewport
//! screen rect — e.g. compute the node's screen-space AABB from
//! `viewport · node_transform · scene_bounds` and guard with
//! `if viewport_rect.intersects(node_screen_aabb) { node.paint(ctx, node_bounds); }`.
//! With the gate in place the off-viewport node's body never runs → `OFF_TAG`
//! absent (GREEN); revert to the unconditional `node.paint(ctx, node_bounds)`
//! → `OFF_TAG` recorded (RED). The in-viewport and straddle nodes paint
//! under BOTH states (they intersect), so the flip is driven solely by the
//! real cull wiring, not by a proxy.
//!
//! Run (single target only — never the whole crate suite):
//!
//! ```text
//! export CARGO_TARGET_DIR=$REPO/.claude/p410-cache
//! cargo test --release -p openapp-scene \
//!   --test seam_p4_11_red_sceneview_paint_culls_offscreen
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::space::{Point, Rect};
use openapp_geo::{Affine, Size, WidgetId};
use openapp_paint::{Color, Image, Paint, Painter, Paragraph, Path, Shadow, Stroke};
use openapp_scene::{SceneNode, SceneView};
use openapp_style::ComputedStyle;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena};

// ───────────────────────────────────────────────────────────────────────────
// Main-thread harness — `SceneView::new` / `with_nodes` constructs a
// `Signal<Affine>`, and openapp-signals requires every Signal touch to land
// on the SAME worker thread. Mirror of the crate's own unit-test / seam-gate
// `on_main` shim and the Phase-4.8 scene witness.
// ───────────────────────────────────────────────────────────────────────────

use openapp_test_worker::on_main;

// ───────────────────────────────────────────────────────────────────────────
// Per-node paint tags. Each node fills its bounds with a uniquely-colored
// solid paint inside its OWN `paint()` body; the `TagRecorder` records the
// fill color so the witness can tell which nodes' paint bodies ran. The
// planned cull suppresses the off-viewport node's body → its tag never
// reaches the recorder.
// ───────────────────────────────────────────────────────────────────────────

const IN_TAG: Color = Color::rgba(0x11, 0x22, 0x33, 0xFF);
const OFF_TAG: Color = Color::rgba(0x44, 0x55, 0x66, 0xFF);
const STRADDLE_TAG: Color = Color::rgba(0x77, 0x88, 0x99, 0xFF);

// ── Local recording painter (the band-aid-immune observer) ─────────────────
//
// Entry-19 `ClipRecorder` pattern, trimmed to the one method this witness
// needs: `fill_rect`. The shared MockPainter would also work for plain
// fill_rect, but a LOCAL recorder keeps the observable explicit and isolated
// (no shared default-impl surface to accidentally false-green through).

struct TagRecorder {
    /// Solid fill colors recorded from `fill_rect` (the per-node tags), in
    /// paint order.
    fills: Vec<Color>,
}

impl TagRecorder {
    fn new() -> Self {
        Self { fills: Vec::new() }
    }

    /// True iff the given tag color was recorded as a `fill_rect`.
    fn tag_present(&self, tag: Color) -> bool {
        self.fills.contains(&tag)
    }
}

impl openapp_paint::PainterSealForTest for TagRecorder {}
impl Painter for TagRecorder {
    fn save(&mut self) {}
    fn restore(&mut self) {}
    fn translate(&mut self, _: f32, _: f32) {}
    fn scale(&mut self, _: f32, _: f32) {}
    fn rotate(&mut self, _: f32) {}
    fn clip_rect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>) {}
    fn clip_rrect(&mut self, _: openapp_geo::space::Rect<openapp_geo::space::Committed>, _: f32) {}
    fn fill_rect(
        &mut self,
        _rect: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        paint: &Paint,
    ) {
        if let Paint::Solid(c) = paint {
            self.fills.push(*c);
        }
    }
    fn fill_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn stroke_rect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn stroke_rrect(
        &mut self,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
        _: &Stroke,
    ) {
    }
    fn fill_path(&mut self, _: &Path, _: &Paint) {}
    fn stroke_path(&mut self, _: &Path, _: &Paint, _: &Stroke) {}
    fn fill_circle(
        &mut self,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
        _: f32,
        _: &Paint,
    ) {
    }
    fn draw_paragraph(
        &mut self,
        _: &dyn Paragraph,
        _: openapp_geo::space::Point<openapp_geo::space::Committed>,
    ) {
    }
    fn draw_image(
        &mut self,
        _: &Image,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
    fn push_layer(&mut self, _: f32) {}
    fn pop_layer(&mut self) {}
    fn draw_shadow(&mut self, _: &Path, _: &Shadow) {}
}

// ───────────────────────────────────────────────────────────────────────────
// A scene node that paints a uniquely-tagged `fill_rect` in its OWN paint
// body. Its `scene_bounds` places it in/off/straddling the viewport. The
// IDENTITY `scene_transform` + IDENTITY viewport make screen space == scene
// space, so the planned `viewport.intersects(scene_bounds)` cull reads
// directly off these bounds.
// ───────────────────────────────────────────────────────────────────────────

struct TagNode {
    bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    tag: Color,
}

impl Renderable for TagNode {
    fn paint(
        &self,
        _: &mut PaintCtx<'_>,
        _: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for TagNode {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.bounds.size))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "TagNode"
    }
}

impl SceneNode for TagNode {
    fn paint_scene(
        &self,
        ctx: &mut openapp_widget::LocalPaintCtx<'_, '_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Local>,
    ) {
        // GENUINE downstream effect: the node's own paint body ran and
        // emitted its tag. The cull suppresses THIS call for the
        // off-viewport node. `bounds` here is the `scene_bounds` SceneView
        // forwards (scene_view.rs:393) — we paint it as our marker.
        ctx.painter.fill_rect(bounds, &Paint::Solid(self.tag));
    }

    fn scene_bounds(&self) -> openapp_geo::space::Rect<openapp_geo::space::Local> {
        self.bounds
    }
    fn z_index(&self) -> i32 {
        0
    }
    fn scene_transform(&self) -> Affine {
        Affine::IDENTITY
    }
}

fn rect<S>(x: f32, y: f32, w: f32, h: f32) -> Rect<S> {
    Rect {
        origin: Point::new(x, y),
        size: Size {
            width: w,
            height: h,
        },
    }
}

/// Drive the PRODUCTION `SceneView::paint` on an UN-registered (inline-node)
/// view through a directly-constructed `PaintCtx`, and return the recorder.
///
/// The view is built via `with_nodes` and NEVER inserted into an arena, so
/// its inline `Vec<N>` survives and the `Renderable::paint` body's inline
/// node loop (scene_view.rs:371 — the cull-gap site) runs. The viewport is
/// IDENTITY (the `SceneView::new` default), so the `200×200` paint rect IS
/// the screen-space viewport against which the planned cull tests each
/// node's screen-space bounds.
fn paint_inline_view(nodes: Vec<TagNode>) -> TagRecorder {
    let view: crate::common::SceneFixture<TagNode> = crate::common::SceneFixture::new(
        SceneView::with_nodes(nodes),
        openapp_geo::space::Rect::new(0.0, 0.0, 200.0, 200.0),
    );
    // Fixture-sanity: the inline buffer must be populated (NOT drained) — if
    // this ever read 0, the view was accidentally registered and the inline
    // loop would paint nothing, masking the cull assertion as a false green.
    assert_eq!(
        view.node_count(),
        3,
        "fixture: the un-registered SceneView must hold all 3 inline nodes; \
         a drained buffer would paint nothing and mask the cull assertion"
    );

    // `PaintCtx::new(painter, &ComputedStyle, scale_factor, widget_id,
    // &WidgetArena)` — the runtime/test construction path. The arena is empty
    // (the view is un-registered) and is only consulted by widget bodies for
    // pseudo-state; `TagNode::paint` does not touch it.
    let style = ComputedStyle::root_default();
    let arena = WidgetArena::new();
    let mut recorder = TagRecorder::new();
    {
        let mut ctx = PaintCtx::new(
            &mut recorder,
            style.clone(),
            1.0,
            WidgetId::from_raw(NonZeroU64::new(0xC011).unwrap()),
            &arena,
        );
        // The paint rect == the 200×200 viewport. Under the IDENTITY
        // viewport this is the screen-space cull region.
        view.paint(&mut ctx, rect(0.0, 0.0, 200.0, 200.0));
    }
    recorder
}

// ───────────────────────────────────────────────────────────────────────────
// WITNESS — SceneView::paint MUST cull nodes whose bounds don't intersect the
// viewport (ARCH §10.3 step 3, docs/ARCHITECTURE.md:4248), while still
// painting in-viewport and partially-overlapping nodes.
// RED today: scene_view.rs:371-396 walks every node and paints it
// unconditionally (no intersection test) → OFF_TAG is recorded.
// ───────────────────────────────────────────────────────────────────────────
#[test]
fn seam_p4_11_sceneview_paint_culls_offscreen_node() {
    on_main(|| {
        let rec = paint_inline_view(vec![
            // IN — fully inside the 200×200 viewport. Must paint.
            TagNode {
                bounds: rect(10.0, 10.0, 20.0, 20.0),
                tag: IN_TAG,
            },
            // OFF — far outside the viewport. Must be culled.
            TagNode {
                bounds: rect(5000.0, 5000.0, 20.0, 20.0),
                tag: OFF_TAG,
            },
            // STRADDLE — straddles the right/bottom edge (extends to
            // (210,210); centroid (200,200) is OUTSIDE). Must paint: an
            // AABB-intersect cull keeps it; a centroid-only cull would drop
            // it (false green).
            TagNode {
                bounds: rect(190.0, 190.0, 20.0, 20.0),
                tag: STRADDLE_TAG,
            },
        ]);

        // (a) Sanity: the in-viewport node painted (the loop ran at all). A
        //     setup failure that painted nothing trips HERE, not the cull
        //     assertion below — keeping the RED attributable to the genuine
        //     cull gap, not a harness error.
        assert!(
            rec.tag_present(IN_TAG),
            "(a) the in-viewport node MUST paint — its IN_TAG fill is absent, \
             so SceneView::paint's inline loop did not run at all (setup \
             failure, NOT the cull gap). Recorded fills = {:?}",
            rec.fills
        );

        // (c) The partial-overlap node survives the cull (pins AABB-intersect;
        //     defeats a centroid-only false green). Asserted BEFORE (b) so a
        //     too-aggressive cull surfaces as a STRADDLE failure rather than
        //     a spurious (b) pass.
        assert!(
            rec.tag_present(STRADDLE_TAG),
            "(c) the partially-overlapping node (bounds (190,190,20,20), \
             extends to (210,210)) MUST survive the cull — ARCH §10.3:4248 \
             culls only nodes whose bounds DON'T INTERSECT the viewport, and \
             this node intersects. Its STRADDLE_TAG is absent → the cull is \
             too aggressive (e.g. a centroid-only test dropped it). Recorded \
             fills = {:?}",
            rec.fills
        );

        // (b) THE LOAD-BEARING RED ASSERTION. The off-viewport node's paint
        //     body must be culled → OFF_TAG ABSENT. Today the unconditional
        //     loop (scene_view.rs:393, `node.paint(ctx, node_bounds)` with no
        //     intersection gate) paints it → OFF_TAG is PRESENT → this FAILS.
        //     EXPECTED TO FAIL until Phase 4.11 card P4.11.24 wires the
        //     AABB-intersect viewport cull.
        assert!(
            !rec.tag_present(OFF_TAG),
            "(b) ARCH §10.3 step 3 (docs/ARCHITECTURE.md:4248): \
             `SceneView::paint` MUST cull nodes whose bounds don't intersect \
             the viewport. The off-viewport node (bounds (5000,5000,20,20), \
             far outside the 200×200 viewport) painted its OFF_TAG anyway — \
             its paint body was NOT culled. The shipped inline loop \
             (crates/openapp-scene/src/scene_view.rs:371-396) walks every \
             node and calls node.paint(ctx, node_bounds) at :393 with NO \
             intersection test. EXPECTED TO FAIL until Phase 4.11 card \
             P4.11.24 inserts the AABB-intersect viewport cull. Recorded \
             fills = {:?}",
            rec.fills
        );
    });
}
