//! **CLASS D / G99 — route-agnostic + multi-popup ADD witnesses for the ONE
//! popup-teardown damage-seeding site.**
//!
//! The primary G99 witness
//! (`seam_d_g99_popup_dismissed_in_layout_damages_this_frame`) drives ONE
//! `popup_when` COMMIT dismiss. These pin that the SAME vacated-region damage is
//! seeded no matter WHICH route removed the entry — because the seed lives at
//! the ONE stack removal in [`openapp_widget::Runtime::dismiss_popup`], not at
//! each caller:
//!
//! * [`escape_route_dismiss_in_tick_seeds_the_vacated_region`] — the Esc
//!   `KeyDown` route (dispatched INSIDE the tick, so the dismiss lands in the
//!   same frame whose paint re-snapshots `bounds_prev`; this is the timing that
//!   drops the rect on the floor pre-fix, exactly as the in-layout `popup_when`
//!   commit does — the routes share the broken path AND the fix).
//! * [`two_stacked_popup_when_dismissed_together_damage_both_rects`] — two
//!   `popup_when` hosts flipped `true → false` in ONE frame each contribute
//!   their OWN vacated rect, so the additive seed list is not a single
//!   overwriting slot.
//!
//! Band-aid-immune: each asserts on the runtime's authoritative per-frame damage
//! (`last_damage_rects_for_test`) covering the popup's OWN committed bounds
//! (read back via `bounds_for_test_support`), never a literal rect. Both are RED
//! on the pre-fix base (the vacated region is dropped by the `bounds_prev`
//! liveness path when the dismiss lands in a frame that re-snapshots), so a fix
//! that only special-cased a single `popup_when` would leave them RED.

#![forbid(unsafe_code)]

use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::OnceLock;

use openapp_geo::{Point, Rect, Size, WidgetId};
use openapp_paint::Paint;
use openapp_platform::{Key, Modifiers, WindowId};
use openapp_signals::{Signal, SignalRuntime};
use openapp_widget::{
    popup_when, PaintCtx, Popup, PopupAnchor, Renderable, Runtime, Widget, WidgetArena,
};

use openapp_test_worker::on_main;

const SIZE: Size = Size {
    width: 400.0,
    height: 300.0,
};

/// A fixed 120×60 popup body that genuinely paints into its bounds.
struct PopupBox;
impl Renderable for PopupBox {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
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

/// Full-window paint-free structural root that adopts inline children (the
/// `popup_when` hosts) into the arena.
struct WindowRoot {
    inline: Option<Vec<Box<dyn Widget>>>,
    ids: Vec<WidgetId>,
}
impl Renderable for WindowRoot {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for WindowRoot {
    // Heat 3 / U5-1 c — the zero door its b1-era default `layout` answered.
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Default::default()))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "WindowRoot"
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
        let m = COUNTER.get_or_init(|| Mutex::new(0x9911_0000));
        let mut g = m.lock().expect("counter mutex");
        let v = *g;
        *g = v.wrapping_add(1);
        v.max(1)
    };
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(id).expect("non-zero id"),
    ))
}

// Popup fixtures use Window origins with identity mapping; retain an independent committed-point oracle.
fn covered(rects: &[Rect], p: openapp_geo::space::Point<openapp_geo::space::Committed>) -> bool {
    rects.iter().any(|r| {
        p.x >= r.origin.x
            && p.x < r.origin.x + r.size.width
            && p.y >= r.origin.y
            && p.y < r.origin.y + r.size.height
    })
}

fn center(
    b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
) -> openapp_geo::space::Point<openapp_geo::space::Committed> {
    openapp_geo::space::Point::new(
        b.origin.x + b.size.width / 2.0,
        b.origin.y + b.size.height / 2.0,
    )
}

/// CLASS D / G99 — the Esc route, dispatched INSIDE the tick, seeds the vacated
/// region on the dismiss frame. (Driving Escape through `tick(&[..])` makes the
/// dismiss land in the same frame whose paint re-snapshots `bounds_prev` — the
/// timing the in-layout commit hits — so it is RED pre-fix, not masked by the
/// dispatch-then-separate-tick `bounds_prev` liveness path.)
#[test]
fn escape_route_dismiss_in_tick_seeds_the_vacated_region() {
    on_main(|| {
        let mut runtime = fresh_runtime();
        let (root_id, _) = runtime.arena_mut().insert_dyn(Box::new(WindowRoot {
            inline: None,
            ids: Vec::new(),
        }) as Box<dyn Widget>);
        runtime.set_root(root_id);
        runtime.tick(&[], SIZE, &mut MockPainter::default());

        let id = runtime.push_popup(
            Popup::new(PopupBox)
                .anchor(PopupAnchor::at_point(openapp_geo::space::Point::new(
                    40.0, 40.0,
                )))
                .dismiss_on_escape(true),
            openapp_widget::OverlayOrigin::Window,
        );
        runtime.tick(&[], SIZE, &mut MockPainter::default());
        runtime.tick(&[], SIZE, &mut MockPainter::default());
        let b = runtime
            .bounds_for_test_support()
            .get(id.widget_id())
            .expect("committed popup bounds");

        // Esc delivered THROUGH the tick — dismiss lands in Step-1, this same
        // frame's paint computes damage + re-snapshots bounds_prev.
        runtime.tick(
            &[openapp_platform::input_recipe::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::default(),
                repeat: false,
            }
            .build()],
            SIZE,
            &mut MockPainter::default(),
        );
        assert_eq!(runtime.popup_stack_depth(), 0, "Escape dismissed the popup");

        let rects = runtime.last_damage_rects_for_test();
        for p in [
            center(b),
            openapp_geo::space::Point::new(b.origin.x + 1.0, b.origin.y + 1.0),
            openapp_geo::space::Point::new(
                b.origin.x + b.size.width - 1.0,
                b.origin.y + b.size.height - 1.0,
            ),
        ] {
            assert!(
                covered(&rects, p),
                "CLASS D / G99 (Escape): a popup dismissed via the Esc route in the \
                 same frame that re-snapshots bounds_prev left its vacated region OUT \
                 of the frame's damage — point {p:?} inside former bounds {b:?} is \
                 outside every damage rect ({rects:?}). The seed at Runtime::dismiss_popup \
                 must cover EVERY route, or the pixels linger."
            );
        }
    });
}

/// CLASS D / G99 — two `popup_when` hosts dismissed in the SAME frame each
/// damage their OWN vacated rect (the additive seed is per-removal).
#[test]
fn two_stacked_popup_when_dismissed_together_damage_both_rects() {
    on_main(|| {
        let open_a = Signal::new(false);
        let open_b = Signal::new(false);

        let mut runtime = fresh_runtime();
        let root = WindowRoot {
            inline: Some(vec![
                Box::new(
                    popup_when(open_a.clone(), || PopupBox)
                        .anchor(PopupAnchor::at_point(Point::new(20.0, 20.0))),
                ),
                Box::new(
                    popup_when(open_b.clone(), || PopupBox)
                        .anchor(PopupAnchor::at_point(Point::new(250.0, 200.0))),
                ),
            ]),
            ids: Vec::new(),
        };
        let (root_id, _) = runtime.arena_mut().insert_dyn(Box::new(root));
        runtime.set_root(root_id);
        runtime.tick(&[], SIZE, &mut MockPainter::default());

        // Open both.
        open_a.set(true);
        open_b.set(true);
        SignalRuntime::flush();
        runtime.tick(&[], SIZE, &mut MockPainter::default());
        assert_eq!(runtime.popup_stack_depth(), 2, "both popups mounted");
        let ids: Vec<WidgetId> = runtime.mounted_popup_ids();
        let mut rects: Vec<openapp_geo::space::Rect<openapp_geo::space::Committed>> = ids
            .iter()
            .map(|&w| {
                runtime
                    .bounds_for_test_support()
                    .get(w)
                    .expect("committed popup bounds")
            })
            .collect();
        rects.sort_by(|r1, r2| r1.origin.x.total_cmp(&r2.origin.x));
        let (ba, bb) = (rects[0], rects[1]);
        assert!(
            !ba.contains(center(bb)) && !bb.contains(center(ba)),
            "test setup: the two popups occupy distinct regions ({ba:?}, {bb:?})"
        );

        // Idle settle, then flip BOTH closed in one frame (two in-layout commit
        // dismisses drained together).
        runtime.tick(&[], SIZE, &mut MockPainter::default());
        open_a.set(false);
        open_b.set(false);
        SignalRuntime::flush();
        runtime.tick(&[], SIZE, &mut MockPainter::default());
        assert_eq!(runtime.popup_stack_depth(), 0, "both dismissed together");

        let damage = runtime.last_damage_rects_for_test();
        assert!(
            covered(&damage, center(ba)),
            "CLASS D / G99: popup A's centre {:?} (bounds {ba:?}) is not covered by \
             this frame's damage ({damage:?}) — a second same-frame dismissal must \
             not evict the first's seeded rect.",
            center(ba)
        );
        assert!(
            covered(&damage, center(bb)),
            "CLASS D / G99: popup B's centre {:?} (bounds {bb:?}) is not covered by \
             this frame's damage ({damage:?}) — both simultaneously-dismissed popups \
             must damage their own vacated region.",
            center(bb)
        );
    });
}
