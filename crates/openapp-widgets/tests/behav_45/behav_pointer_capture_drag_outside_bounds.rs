//! CARD POINTER-CAPTURE (bug #12, MED) — band-aid-immune RED witness for the
//! missing runtime pointer-capture during a left-button press-drag.
//!
//! ════════════════════════════════════════════════════════════════════════════
//! THE BUG. `Runtime::dispatch_event_inner` recomputes the spatial dispatch
//! `target_path` via a FRESH `hit_test` for EVERY pointer event
//! (runtime.rs ~5448/5455). It tracks `mouse_down_target` (the press target)
//! but uses it ONLY to flip the ACTIVE pseudo-state — never to REDIRECT the
//! in-flight `MouseMove`/`MouseUp` back to that press target. So the moment a
//! left-drag's cursor leaves the pressed widget's AABB, the fresh hit-test path
//! no longer contains that widget, the dispatcher stops delivering the
//! `MouseMove` to its `handle`, and the drag FREEZES.
//!
//! The canonical victim is a `ScrollArea` scrollbar-thumb drag: the thumb-drag
//! `MouseMove` arm (`openapp-widgets/src/scroll.rs:958`) maps the offset off the
//! RAW window-local `pos.y` and needs NOTHING but to keep RECEIVING the move.
//! Once the cursor exits the ScrollArea rectangle, the runtime stops delivering,
//! `controller.offset` stops following the pointer, and the drag is dead.
//!
//! ─────────────────────────────────────────────────────────────────────────────
//! WITNESS. Mount a REAL `ScrollArea` (overflowing content → a draggable
//! vertical thumb) under a structural `Root` that places it at a KNOWN rect, and
//! drive the REAL runtime:
//!   1. `tick` → the layout pass publishes the ScrollArea's bounds AND
//!      `ScrollArea::paint` caches `last_bounds` + commits `viewport_size`.
//!   2. directly set `content_size` >> `viewport_size` on the controller (the
//!      thumb-hit branch at scroll.rs:904 gates on `content.height >
//!      bounds.size.height`), so a draggable thumb exists.
//!   3. `dispatch_event(MouseDown)` ON THE THUMB (right edge, top of track) →
//!      the ScrollArea begins a Y-axis thumb drag (`is_dragging == true`).
//!   4. `dispatch_event(MouseMove)` to a point FAR OUTSIDE the ScrollArea's AABB
//!      (well left of, and well below, the panel) — a genuine drag past the
//!      widget edge.
//!   5. ASSERT `controller.offset.get().y` ADVANCED to follow the drag.
//!
//! TODAY step 5 FAILS: the outside-bounds `MouseMove` hit-tests to a path that
//! does NOT contain the ScrollArea, so its `handle` is never invoked and the
//! offset is FROZEN at its post-MouseDown value. It greens ONLY when the runtime
//! implements real pointer capture — routing the in-flight `MouseMove`/`MouseUp`
//! to the press target (`mouse_down_target`) instead of the fresh hit-test path
//! for the press→drag→release window.
//!
//! A second assertion proves the capture is RELEASED on `MouseUp`: after the
//! release a fresh outside-bounds `MouseMove` must NOT move the offset (no
//! sticky-capture leak).
//!
//! ─────────────────────────────────────────────────────────────────────────────
//! Band-aid immunity. The witness drives the REAL `Runtime::dispatch_event`
//! against the REAL `ScrollArea` widget (NO direct `ScrollArea::handle` call,
//! NO test-only offset poke) and asserts on the production observable
//! `ScrollController::offset_signal`. The only way to green it is to make the runtime
//! keep delivering the drag move to the press target — i.e. the actual fix.
//!
//! AP#18 revert-replay: revert the pointer-capture redirect in
//! `dispatch_event_inner` → the outside-bounds `MouseMove` hit-tests away from
//! the ScrollArea again → the offset freezes → this witness re-REDs.
//!
//! DO NOT delete / `#[ignore]` / weaken / invert.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Point, Size, WidgetId};
use openapp_paint::test_support::MockPainter;
use openapp_platform::{EventResult, Modifiers, MouseButton, WindowId};
use openapp_signals::SignalScope;
use openapp_style::Dimension;
use openapp_widget::{
    LayoutStyle, PaintCtx, Renderable, Runtime, StructuralChildPlacement, StructuralPlacement,
    TaffyStyleContribution, Widget, WidgetArena,
};
use openapp_widgets::{scroll_area, ScrollArea, ScrollController};

// ── `on_main` single-worker serializer (canonical crate template) ─────────────
//
// The `openapp-signals` runtime is main-thread-pinned (`assert_main_thread`); a
// single-worker serializer runs every test body on ONE worker thread so the
// thread-affinity flake (task_7cb0d392) cannot fire.

use openapp_widgets_testkit::on_main;

// ── Geometry ──────────────────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 400.0,
    height: 400.0,
};

// The ScrollArea panel — placed by the structural Root at this rect. The
// scrollbar thumb's vertical track lives on the panel's RIGHT EDGE
// (x ∈ [right − 12, right)); the thumb starts at the top (offset 0).
const PANEL_RECT: openapp_geo::space::Rect<openapp_geo::space::Local> = openapp_geo::space::Rect {
    origin: openapp_geo::space::Point::new(40.0, 40.0),
    size: Size {
        width: 200.0,
        height: 200.0,
    },
};

// SCROLLBAR_WIDTH in scroll.rs is 12.0; the vertical track strip is the right
// 12px of the panel. We press the horizontal CENTER of that strip.
const SCROLLBAR_WIDTH: f32 = 12.0;

// ── A trivial leaf child for the ScrollArea content ───────────────────────────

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
            width: 100.0,
            height: CONTENT_H,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "Leaf"
    }

    /// w5-14b — a leaf MUCH taller than the 200px viewport, so a draggable
    /// vertical thumb exists: the layout solves this extent and the
    /// ScrollArea's declaration commits it (the runtime owns `content_size`).
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        openapp_widget::LayoutStyle::default()
            .with_width(Dimension::Px(100.0))
            .with_height(Dimension::Px(CONTENT_H))
    }
}

/// The leaf's (the content's) height.
const CONTENT_H: f32 = 2000.0;

// ── Root that places the ScrollArea node at PANEL_RECT ─────────────────────────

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

/// Mount a real `ScrollArea` (with an overflowing controller) under a Root at
/// PANEL_RECT, settle the first layout/paint, and return `(runtime, painter,
/// controller)`. The controller's `content_size` is set MUCH taller than the
/// viewport so a draggable vertical thumb exists.
fn mount() -> (Runtime, MockPainter, ScrollController) {
    let mut rt = Runtime::new(WindowId::from_raw(NonZeroU64::new(1).expect("nz")));
    let area: ScrollArea<Leaf> = rt.scope_run(|| scroll_area(Leaf));
    let controller = area.controller().clone();

    let root = Root::new(Box::new(area) as Box<dyn Widget>);
    let (root_id, _) = rt.insert_dyn_scoped(Box::new(root) as Box<dyn Widget>);
    rt.set_root(root_id);

    let mut painter = MockPainter::new();
    // First ticks publish the ScrollArea's bounds AND run its paint (caches
    // last_bounds + commits viewport_size from the painted rect).
    pump(&mut rt, &mut painter, 2);

    // The content (the 2000px leaf) overflows the 200px viewport: a real Y
    // thumb exists once the runtime commits the extents.
    pump(&mut rt, &mut painter, 1);

    (rt, painter, controller)
}

// A press point on the vertical thumb: horizontal center of the right-edge
// track strip, near the TOP of the track (offset 0 → thumb at top).
fn thumb_press_point() -> Point {
    openapp_geo::space::Point::new(
        PANEL_RECT.origin.x + PANEL_RECT.size.width - SCROLLBAR_WIDTH * 0.5,
        PANEL_RECT.origin.y + 4.0,
    )
}

// A point FAR outside the ScrollArea's AABB — well left of the panel AND well
// below it. The fresh hit-test for this point does NOT resolve into the
// ScrollArea, so without pointer capture the drag MouseMove is never delivered.
fn far_outside_point() -> Point {
    openapp_geo::space::Point::new(5.0, PANEL_RECT.origin.y + PANEL_RECT.size.height + 120.0)
}

// ═════════════════════════════════════════════════════════════════════════════
//  WITNESS — a thumb drag whose cursor leaves the ScrollArea bounds must still
//  follow the pointer (the runtime must keep delivering the MouseMove to the
//  press target via pointer capture).
// ═════════════════════════════════════════════════════════════════════════════

#[test]
fn pointer_capture_thumb_drag_follows_cursor_outside_bounds() {
    on_main(|| {
        let outer = SignalScope::new();
        outer.run(|| {
            let (mut rt, mut painter, controller) = mount();

            // Sanity: thumb is at the top, offset starts at 0.
            assert_eq!(
                controller.offset_signal().get().y,
                0.0,
                "setup: scroll offset must start at 0 (thumb at top of track)"
            );

            // ── MouseDown on the thumb (begins the Y-axis thumb drag). ──────────
            let press = thumb_press_point();
            let r = rt.dispatch_event(&{
                let __w606_input_0 = press;
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                    click_count: 1,
                }
                .build()
            });
            assert_eq!(
                r,
                EventResult::Handled,
                "the MouseDown on the scrollbar thumb (at {press:?}) must be \
                 Handled by the ScrollArea — if it is Ignored, the thumb/track \
                 geometry assumptions in this witness are wrong (not the bug under \
                 test). Expected the right-edge vertical track to claim the press."
            );
            // A press on the thumb does NOT itself move the offset (the thumb is
            // grabbed in place); the offset is still 0 here.
            let after_press = controller.offset_signal().get().y;

            // ── MouseMove FAR OUTSIDE the ScrollArea's AABB ─────────────────────
            // A genuine drag dragging the thumb DOWN, but the cursor has left the
            // widget rectangle. Without pointer capture the runtime hit-tests this
            // point away from the ScrollArea and never delivers the move.
            let outside = far_outside_point();
            rt.dispatch_event(&{
                let __w606_input_0 = outside;
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });

            let dragged = controller.offset_signal().get().y;

            // ── THE RED POINT ───────────────────────────────────────────────────
            assert!(
                dragged > after_press + 1.0,
                "BUG #12 (no pointer capture): a scrollbar-thumb drag whose cursor \
                 left the ScrollArea bounds FROZE. After MouseDown on the thumb \
                 (offset {after_press}) and a MouseMove to {outside:?} — FAR below \
                 and left of the panel {PANEL_RECT:?} — the scroll offset must have \
                 ADVANCED to follow the drag, but it is STUCK at {dragged}. The \
                 runtime recomputes the dispatch target_path via a FRESH hit_test \
                 for every pointer event (runtime.rs ~5455); once the cursor leaves \
                 the pressed widget's AABB that path no longer contains the \
                 ScrollArea, so its MouseMove handler (scroll.rs:958, which maps the \
                 offset off the raw pos.y) is never invoked and the drag dies. FIX: \
                 implement pointer capture — while a left-button press-drag is in \
                 flight, route MouseMove/MouseUp to the press target \
                 (mouse_down_target) instead of the fresh hit-test path."
            );

            // ── CAPTURE RELEASE — no sticky-capture leak after MouseUp. ─────────
            // Release outside the bounds (the natural place a drag ends after the
            // cursor wandered off). The drag must end (capture released).
            rt.dispatch_event(&{
                let __w606_input_0 = outside;
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            let after_release = controller.offset_signal().get().y;

            // A post-release MouseMove (still outside the bounds) must NOT move the
            // offset — the capture is GONE, so this move hits nothing and is inert.
            let further_down = openapp_geo::space::Point::new(outside.x, outside.y + 200.0);
            rt.dispatch_event(&{
                let __w606_input_0 = further_down;
                let pos: Point = __w606_input_0;

                openapp_platform::input_recipe::MouseMove {
                    pos,
                    modifiers: Modifiers::NONE,
                }
                .build()
            });
            assert_eq!(
                controller.offset_signal().get().y,
                after_release,
                "after MouseUp the pointer capture must be RELEASED: a subsequent \
                 outside-bounds MouseMove (to {further_down:?}) must NOT move the \
                 scroll offset (it stayed at {after_release}). A capture that leaks \
                 past the matching MouseUp would keep dragging the thumb with a \
                 button that is no longer pressed."
            );

            // Keep the painter live (silences unused warnings on some paths).
            pump(&mut rt, &mut painter, 1);
        });
    });
}
