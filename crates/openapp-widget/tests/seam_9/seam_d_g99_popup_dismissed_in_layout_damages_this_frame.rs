//! **CLASS D (ordering within one frame / dispatch) — G99: a popup dismissed
//! from INSIDE the layout pass must have its vacated region in THIS frame's
//! damage, or its pixels linger.**
//!
//! # Instance (framework)
//!
//! `crates/openapp-widget/src/reactive.rs` `PopupWhen::reconcile` (~:1289-1315)
//! runs from `Renderable::layout` (it subscribes to `open`), and on a
//! `true → false` flip enqueues a deferred `Runtime::dismiss_popup`
//! (`crates/openapp-widget/src/runtime.rs` ~:5171) that DRAINS at the end of the
//! same layout pass — i.e. popup-stack state is MUTATED from inside layout,
//! before this frame's paint. If that in-layout teardown does not contribute the
//! popup's vacated rect to `compute_damage_set` (run during `paint`), partial
//! repaint clears/repaints only the untouched regions and the popup's last
//! painted pixels persist on the retained surface — the "menu looked stuck open"
//! symptom (G99 field note).
//!
//! # The invariant this pins
//!
//! State removed inside layout is reflected in THAT frame's damage:
//! `dismiss_popup` marks the vacated popup widget paint-dirty and the frame's
//! `compute_damage_set` adds its `bounds_prev`, so the union of the frame's
//! damage rects COVERS the region the popup occupied. (The general fix is the
//! commit-then-damage step already documented in `dismiss_popup`'s "WAKE THE
//! WINDOW" block: any reconcile that removes paintable state must seed that
//! state's prior bounds into the same frame's damage.)
//!
//! # What RED means
//!
//! On the dismiss frame the union of `Runtime::last_damage_rects_for_test()`
//! does NOT cover the popup's committed bounds (empty damage, or damage confined
//! to other regions) — the vacated pixels are outside the repaint set and would
//! linger. GREEN: the vacated bounds are covered.
//!
//! NOTE (sweep instruction): card G99 is being fixed on a parallel branch; this
//! witness is written to the invariant and is expected to be GREEN once that
//! fix has landed on this base. Its RED/GREEN status at author time is recorded
//! in the class report.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_paint::Paint;
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::{popup_when, PaintCtx, Renderable, Runtime, Widget, WidgetArena};

use openapp_test_worker::on_main;

const SIZE: Size = Size {
    width: 400.0,
    height: 300.0,
};

/// Popup content: a fixed 120×60 box (a real, non-zero paintable rect so it
/// occupies a definite region the damage must cover on dismiss).
struct PopupBox;
impl Renderable for PopupBox {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Ink a solid fill so the widget genuinely paints into its bounds
        // (the MockPainter drops it, but this keeps the widget on the real
        // paint path rather than a paint-free no-op leaf).
        ctx.painter.fill_rect(
            bounds,
            &Paint::Solid(openapp_paint::Color::from_rgba_u32(0x2060_c0ff)),
        );
    }
}
impl Widget for PopupBox {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: 120.0,
            height: 60.0,
        }))
    }
    fn layout_style(&self) -> openapp_widget::LayoutStyle {
        // The shared intrinsic root consumes the actual declaration; the
        // removed popup fallback no longer calls Renderable::layout.
        openapp_widget::LayoutStyle::default()
            .with_width(openapp_style::Dimension::Px(120.0))
            .with_height(openapp_style::Dimension::Px(60.0))
    }

    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "PopupBox"
    }
}

/// Full-window structural root so the paint viewport is non-zero and the
/// `popup_when` host has a place in the tree.
struct FullWindowRoot {
    inline: Option<Vec<Box<dyn Widget>>>,
    ids: Vec<WidgetId>,
}
impl Renderable for FullWindowRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FullWindowRoot {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FullWindowRoot"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        if let Some(kids) = self.inline.take() {
            for k in kids {
                let (id, _h) = arena.insert_dyn(k);
                self.ids.push(id);
            }
        }
    }
}

use openapp_paint::test_support::mock::MockPainter;
fn fresh_runtime() -> Runtime {
    static COUNTER: OnceLock<Mutex<u64>> = OnceLock::new();
    let id = {
        let m = COUNTER.get_or_init(|| Mutex::new(0x9900_0000));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

/// Is `p` inside at least one rect of `rects`?
fn covered(rects: &[Rect], p: Point) -> bool {
    rects.iter().any(|r| r.contains(p))
}

/// CLASS D / G99 — dismissing a `popup_when` (open → false) reconciles inside
/// layout; the vacated popup region MUST be in that frame's damage.
#[test]
fn popup_dismissed_inside_layout_is_covered_by_this_frames_damage() {
    on_main(|| {
        let open = Signal::new(false);

        let mut runtime = fresh_runtime();
        let root = FullWindowRoot {
            inline: Some(vec![Box::new(popup_when(open.clone(), || PopupBox))]),
            ids: Vec::new(),
        };
        let (root_id, _) = runtime.arena_mut().insert_dyn(Box::new(root));
        runtime.set_root(root_id);

        // Frame 0: initial (closed).
        runtime.tick(&[], SIZE, &mut MockPainter::default());
        assert_eq!(runtime.popup_stack_depth(), 0, "starts closed");

        // Frame 1: OPEN. The reconcile enqueues a deferred mount, drained inside
        // this frame's layout; the popup is on the stack and painted.
        open.set(true);
        SignalRuntime::flush();
        runtime.tick(&[], SIZE, &mut MockPainter::default());
        assert_eq!(
            runtime.popup_stack_depth(),
            1,
            "the popup mounted on the open frame"
        );
        let popup_id = runtime
            .popup_stack_topmost_id()
            .expect("a mounted popup id")
            .widget_id();
        let popup_bounds = runtime
            .bounds_for_test_support()
            .get(popup_id)
            .expect("the mounted popup has committed bounds");
        assert!(
            popup_bounds.size.width > 0.0 && popup_bounds.size.height > 0.0,
            "precondition: the popup occupies a non-zero region ({popup_bounds:?})"
        );

        // Frame 2: idle settle — clears the open frame's dirty bits so the
        // dismiss frame's damage is attributable to the dismissal alone (and
        // partial repaint has stabilised past the all-dirty first frames).
        runtime.tick(&[], SIZE, &mut MockPainter::default());

        // Frame 3: DISMISS. `open → false` reconciles inside layout, draining a
        // deferred `dismiss_popup` at the end of the layout pass, before paint.
        open.set(false);
        SignalRuntime::flush();
        runtime.tick(&[], SIZE, &mut MockPainter::default());
        assert_eq!(
            runtime.popup_stack_depth(),
            0,
            "the popup was dismissed on the flip frame"
        );

        let rects = runtime.last_damage_rects_for_test();

        // Sample the vacated region: the popup's center + its four inset
        // corners must all lie inside the frame's damage.
        let b = popup_bounds;
        let inset = 1.0;
        let probes = [
            Point::new(
                b.origin.x + b.size.width / 2.0,
                b.origin.y + b.size.height / 2.0,
            ),
            Point::new(b.origin.x + inset, b.origin.y + inset),
            Point::new(b.origin.x + b.size.width - inset, b.origin.y + inset),
            Point::new(b.origin.x + inset, b.origin.y + b.size.height - inset),
            Point::new(
                b.origin.x + b.size.width - inset,
                b.origin.y + b.size.height - inset,
            ),
        ];

        for p in probes {
            assert!(
                covered(&rects, p),
                "CLASS D / G99: the popup was dismissed from INSIDE the layout pass \
                 (PopupWhen::reconcile → deferred dismiss_popup), but its vacated \
                 region is not covered by this frame's damage — point {p:?} inside \
                 the popup's former bounds {b:?} lies outside every damage rect \
                 ({rects:?}). Under partial repaint the popup's last pixels would \
                 linger on the retained surface. The in-layout teardown must seed \
                 the vacated bounds into this frame's compute_damage_set."
            );
        }
    });
}

/// CLASS D / G99 — CHARACTERISATION arm. Distinguishes "the vacated region is
/// erased one frame LATE (on the next reclaim tick)" from "it is never erased"
/// (permanent linger). Runs three follow-up frames after the dismissal and pins
/// that SOME frame's damage covers the popup centre. RED at author time means
/// the region is never repainted on any of the settle frames — a permanent
/// linger, the stronger reading of G99.
#[test]
fn the_vacated_region_is_eventually_repainted_after_dismiss() {
    on_main(|| {
        let open = Signal::new(false);

        let mut runtime = fresh_runtime();
        let root = FullWindowRoot {
            inline: Some(vec![Box::new(popup_when(open.clone(), || PopupBox))]),
            ids: Vec::new(),
        };
        let (root_id, _) = runtime.arena_mut().insert_dyn(Box::new(root));
        runtime.set_root(root_id);

        runtime.tick(&[], SIZE, &mut MockPainter::default());
        open.set(true);
        SignalRuntime::flush();
        runtime.tick(&[], SIZE, &mut MockPainter::default());
        let popup_id = runtime
            .popup_stack_topmost_id()
            .expect("mounted popup id")
            .widget_id();
        let b = runtime
            .bounds_for_test_support()
            .get(popup_id)
            .expect("committed popup bounds");
        let center = Point::new(
            b.origin.x + b.size.width / 2.0,
            b.origin.y + b.size.height / 2.0,
        );
        runtime.tick(&[], SIZE, &mut MockPainter::default()); // idle settle

        open.set(false);
        SignalRuntime::flush();

        // The dismiss frame + three follow-up frames. Collect every damage set.
        let mut per_frame: Vec<Vec<Rect>> = Vec::new();
        for _ in 0..4 {
            runtime.tick(&[], SIZE, &mut MockPainter::default());
            per_frame.push(runtime.last_damage_rects_for_test());
        }

        let ever_covered = per_frame.iter().any(|rects| covered(rects, center));
        assert!(
            ever_covered,
            "CLASS D / G99: the dismissed popup's centre {center:?} (former bounds \
             {b:?}) was NOT covered by ANY of the dismiss frame or the three \
             following frames' damage sets ({per_frame:?}) — the vacated region is \
             never repainted, so the popup's last pixels linger permanently under \
             partial repaint (the \"menu stuck open\" symptom), not merely one \
             frame late."
        );
    });
}
