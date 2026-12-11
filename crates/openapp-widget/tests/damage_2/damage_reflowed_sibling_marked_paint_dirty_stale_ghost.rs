//! **Stale-ghost RED witness — a REFLOWED sibling (bounds moved, NOT
//! signal-dirty) must be marked `paint_dirty` and contribute its
//! `prev ∪ current` rect to the `DamageSet`.**
//!
//! # The bug this pins (root-caused, high confidence)
//!
//! The per-pass bounds-commit walk (`runtime.rs` Move-B, the
//! `connected_rects` loop) computes `commit_cache_hit =
//! prev_bounds.get(id) == Some(committed)` but TODAY uses it ONLY for a
//! trace span — it never marks paint. So a widget whose committed bounds
//! CHANGED (it moved / resized) but which is NOT itself signal-dirty is
//! never `paint_dirty`. Under partial repaint (`skip_self` keyed on the
//! damage rect) its OLD pixels are not erased and its NEW pixels are not
//! drawn → a STALE GHOST at the vacated region. Today's full-window
//! over-damage collapse MASKS this (every frame is a full repaint), but
//! the moment partial repaint engages the ghost is real.
//!
//! # The scene
//!
//! A fixed-`Px×Px` root (so the `ancestor_walk_for_layout` dirty cascade
//! STOPS at the root — it never reaches the siblings) lays out two leaves
//! in a default flex ROW: `mover` (a `ResizingLeaf` driven by a
//! `LayoutAffecting` signal) at index 0, and `bystander` (a clean fixed
//! leaf, NOT subscribed to any signal) at index 1. When `mover` grows /
//! shrinks, the flex row re-packs and `bystander` SLIDES horizontally —
//! its committed `bounds.origin.x` changes — even though `bystander`
//! itself never went dirty.
//!
//! # The observable
//!
//! After the damaging frame's `layout`:
//!   (1) `bystander`'s committed bounds MOVED (premise check), AND
//!   (2) `bystander`'s `paint_dirty` bit is `true` (the fix's commit-walk
//!       paint-on-bounds-change), AND
//!   (3) after `paint`, the `DamageSet` (read via
//!       `last_damage_rects_for_test`) CONTAINS the `bystander`'s
//!       `prev ∪ current` region (so partial repaint repaints it and the
//!       ghost is erased).
//!
//! RED today: `bystander.paint_dirty == false` after layout, and its
//! vacated region is absent from the damage set. GREEN after the fix
//! marks paint on every bounds-changed node in the commit walk.
//!
//! # SEAM-TEST-TAXONOMY kind: mechanism-witness (commit-walk
//! paint-on-bounds-change → reflowed sibling enters the damage set).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Rect, Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_style::Dimension;
use openapp_widget::{LayoutStyle, PaintCtx, Renderable, Runtime, Widget, WidgetArena};

// ── Singleton worker (signal thread-affinity) ─────────────────────────

use openapp_test_worker::on_main;

// ── Fixtures ──────────────────────────────────────────────────────────

/// A leaf whose intrinsic main-axis size is driven by a `Signal<f32>`
/// read on its layout-feeding surfaces. Writing the signal marks IT
/// paint_dirty (`mark_layout`) and changes its size so the flex row
/// re-packs and the trailing sibling moves.
struct ResizingLeaf {
    side: Signal<f32>,
}
impl Renderable for ResizingLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ResizingLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "ResizingLeaf"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let s = self.side.get();
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: s,
            height: s,
        }))
    }
}

/// A clean, fixed-size leaf — NOT subscribed to any signal. Its only
/// reason to repaint is that the flex row RE-PACKED and slid it sideways.
const BYSTANDER_SIDE: f32 = 60.0;
struct Bystander;
impl Renderable for Bystander {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for Bystander {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Bystander"
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: BYSTANDER_SIDE,
            height: BYSTANDER_SIDE,
        }))
    }
}

/// Fixed-`Px×Px` root → the `ancestor_walk_for_layout` cascade stops here
/// (it never reaches the siblings), so the ONLY way `bystander` can be
/// marked paint_dirty is the commit-walk bounds-change detection.
struct Root {
    sizing: LayoutStyle,
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Root {
    fn new(children: Vec<Box<dyn Widget>>) -> Self {
        Self {
            sizing: LayoutStyle::default()
                .with_width(Dimension::Px(VIEWPORT.width))
                .with_height(Dimension::Px(VIEWPORT.height)),
            inline: children,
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

const VIEWPORT: Size = Size {
    width: 600.0,
    height: 600.0,
};

/// Does `outer` contain `inner` (within a small tolerance)?
// This fixture has no transform/scroll; compare native damage with its independent committed oracle.
fn contains(outer: Rect, inner: openapp_geo::space::Rect<openapp_geo::space::Committed>) -> bool {
    let tol = 0.6_f32;
    outer.origin.x <= inner.origin.x + tol
        && outer.origin.y <= inner.origin.y + tol
        && outer.origin.x + outer.size.width + tol >= inner.origin.x + inner.size.width
        && outer.origin.y + outer.size.height + tol >= inner.origin.y + inner.size.height
}

fn paint_dirty(runtime: &Runtime, id: WidgetId) -> bool {
    runtime
        .arena()
        .dirty_bits_for(id)
        .expect("sidecar entry")
        .paint_dirty()
}

// SEAM-TEST-TAXONOMY: cell=D1×L4; kind=mechanism-witness; mechanism=commit-walk-marks-paint-on-bounds-change-reflowed-sibling
#[test]
fn reflowed_sibling_is_marked_paint_dirty_and_enters_damage_set() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let side = Signal::new(40.0_f32);

            let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).unwrap()));
            let mover = ResizingLeaf { side: side.clone() };
            let bystander = Bystander;
            let root = Root::new(vec![Box::new(mover), Box::new(bystander)]);
            let (root_id, _) = runtime
                .arena_mut()
                .insert_dyn(Box::new(root) as Box<dyn Widget>);
            runtime.set_root(root_id);

            let mut kids: Vec<WidgetId> = Vec::new();
            runtime.arena().get(root_id).unwrap().children(&mut kids);
            assert_eq!(kids.len(), 2, "root has 2 children");
            let _mover_id = kids[0];
            let bystander_id = kids[1];

            // ── Frame 1: layout + paint at side=40.
            runtime.layout(VIEWPORT);
            {
                let mut spy = openapp_paint::test_support::MockPainter::default();
                runtime.paint(&mut spy);
            }
            let b_frame1 = runtime
                .bounds_for_test_support()
                .get(bystander_id)
                .expect("bystander has frame-1 bounds");

            // ── Frame 2: GROW the mover 40 → 200. The flex row re-packs;
            //    the bystander slides RIGHT by 160px. The bystander is
            //    NOT signal-dirty.
            side.set(200.0);
            let _ = runtime.flush_signals();

            // Sanity: the signal write did NOT dirty the bystander at the
            // propagation site (only the mover + the fixed-Px root chain
            // is touched, and the root chain stops AT the root).
            assert!(
                !paint_dirty(&runtime, bystander_id),
                "premise: the bystander must NOT be paint_dirty from the signal write \
                 (it subscribes to nothing; the ancestor cascade never reaches a sibling). \
                 If it is already dirty here the witness premise is broken."
            );

            // Now run the layout pass — the commit walk observes the
            // bystander's bounds CHANGE.
            runtime.layout(VIEWPORT);

            let b_frame2 = runtime
                .bounds_for_test_support()
                .get(bystander_id)
                .expect("bystander has frame-2 bounds");

            // ── (1) PREMISE: the bystander genuinely MOVED.
            assert!(
                (b_frame2.origin.x - b_frame1.origin.x).abs() > 1.0,
                "premise: the bystander must SLIDE when the mover grows (flex re-pack). \
                 frame1.x = {}, frame2.x = {}. If it did not move, the reflow scenario \
                 is not exercised.",
                b_frame1.origin.x,
                b_frame2.origin.x
            );

            // ── (2) THE FIX: the moved bystander is marked paint_dirty by
            //        the commit walk (bounds changed, even though it is not
            //        signal-dirty). RED today.
            assert!(
                paint_dirty(&runtime, bystander_id),
                "STALE-GHOST: the bystander MOVED (frame1.x={} → frame2.x={}) but is NOT \
                 signal-dirty, so the commit walk MUST mark it paint_dirty (its old pixels \
                 must be erased + new pixels drawn under partial repaint). It is NOT marked \
                 today — the commit_cache_hit==false case feeds only a trace span. After the \
                 fix it is marked.",
                b_frame1.origin.x,
                b_frame2.origin.x
            );

            // ── (3) Both the bystander's OLD (vacated) region AND its NEW
            //        region are in the DamageSet, so partial repaint erases
            //        the ghost AND redraws it at its new position. The
            //        `DamageSet` coalesces overlapping contributions, so the
            //        two regions may land in DIFFERENT rects (the vacated
            //        region overlaps the grown mover's damage rect and merges
            //        with it; the new region is its own rect). The correct
            //        property is therefore "each region is covered by SOME
            //        damage rect", not "one rect contains the whole union".
            {
                let mut spy = openapp_paint::test_support::MockPainter::default();
                runtime.paint(&mut spy);
            }
            let rects = runtime.last_damage_rects_for_test();
            let prev_covered = rects.iter().any(|r| contains(*r, b_frame1));
            let current_covered = rects.iter().any(|r| contains(*r, b_frame2));
            assert!(
                prev_covered,
                "STALE-GHOST: the bystander's OLD (vacated) region {b_frame1:?} must be covered \
                 by some damage rect so partial repaint ERASES the ghost. Damage rects = {rects:?}."
            );
            assert!(
                current_covered,
                "STALE-GHOST: the bystander's NEW region {b_frame2:?} must be covered by some \
                 damage rect so partial repaint REDRAWS it at its new position. Damage rects = \
                 {rects:?}."
            );
        });
    });
}
