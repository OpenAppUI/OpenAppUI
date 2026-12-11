//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ Phase 6.6 AIRTIGHT (shadow-sizing unit) — DLS-2 grid content-floor ║
//! ║ finitization.                                                       ║
//! ║                                                                    ║
//! ║ A grid child whose `measure_context(theme)(None)` returns a        ║
//! ║ NON-FINITE size, placed in an `Auto`-max (intrinsic) track, must    ║
//! ║ NOT leak `±Inf` into the committed `WidgetBounds` sidecar OR the    ║
//! ║ shadow solve. Before the fix `grid_leaf_shadow_style` stamped the   ║
//! ║ raw content floor as `Length(s.width/height)` (shadow.rs ~3123 /    ║
//! ║ 3127) with NO finitization (unlike the sibling track / gap / W1b    ║
//! ║ overlay paths), so an `Inf` floor made the Auto track resolve to    ║
//! ║ `Inf` and the container + downstream sibling origins go non-finite. ║
//! ║                                                                    ║
//! ║ Observable: the resolved per-`WidgetId` rects from BOTH the         ║
//! ║ committed `Runtime::bounds_for_test_support()` sidecar AND the      ║
//! ║ `Runtime::shadow_parity_report_for_test()` solve — every coordinate ║
//! ║ MUST be finite. `measure_context` / `taffy_style_contribution` are  ║
//! ║ PUBLIC `Widget` trait methods, so a custom Widget returning a       ║
//! ║ non-finite size is a real input surface (the DLS-1 class).          ║
//! ║                                                                    ║
//! ║ AP#18 revert-replay: dropping the `finitize_length` wrap on the     ║
//! ║ content-floor stamp re-leaks `Inf` → RED.                           ║
//! ║                                                                    ║
//! ║ DO NOT delete / `#[ignore]` / weaken assertions.                   ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! Run:
//! ```text
//! cargo test -p openapp-widget --test seam_p66_grid_content_floor_finite
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
use openapp_layout::GridTrack;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::Grid;

// ── Singleton worker (thread-affinity routing for the signals runtime) ──

use openapp_widgets_testkit::on_main;

const VIEW: Size = Size {
    width: 400.0,
    height: 200.0,
};

/// A leaf whose `measure_context(None)` reports a NON-FINITE size on a chosen
/// axis — the adversarial grid content-floor input. The other axis is finite.
struct FloorBox {
    w: f32,
    h: f32,
}

impl Renderable for FloorBox {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for FloorBox {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FloorBox"
    }
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let (w, h) = (self.w, self.h);
        Some(Box::new(move |input: openapp_widget::MeasureInput| {
            let _proposed = input.width;
            let size = {
                Size {
                    width: w,
                    height: h,
                }
            };
            openapp_widget::Measured::new(openapp_geo::Size {
                width: size.width,
                height: input.height.unwrap_or(size.height),
            })
        }))
    }
}

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(seed).expect("non-zero window seed"),
    ))
}

/// Assert every coordinate of every committed + shadow rect is finite.
fn assert_all_finite(label: &str, rt: &mut Runtime, root: WidgetId) {
    // Committed sidecar (the rects paint / hit-test consume).
    let bounds = rt.bounds_for_test_support();
    let mut probe = vec![root];
    let mut idx = 0;
    let mut all_ids: Vec<WidgetId> = Vec::new();
    while idx < probe.len() {
        let id = probe[idx];
        idx += 1;
        all_ids.push(id);
        if let Some(w) = rt.arena().get(id) {
            let mut kids = Vec::new();
            w.children(&mut kids);
            probe.extend(kids);
        }
    }
    for id in &all_ids {
        if let Some(r) = bounds.get(*id) {
            assert!(
                r.origin.x.is_finite()
                    && r.origin.y.is_finite()
                    && r.size.width.is_finite()
                    && r.size.height.is_finite(),
                "DLS-2 ({label}) — committed WidgetBounds for id {raw} is NON-FINITE: \
                 {r:?}. A non-finite grid content floor leaked into the committed \
                 rect (the finitize_length wrap on the content-floor stamp was \
                 dropped).",
                raw = id.raw().get(),
            );
        }
    }

    // Shadow solve (the parity-report producer).
    let report = rt.shadow_parity_report_for_test(VIEW);
    for (id, r) in &report {
        assert!(
            r.origin.x.is_finite()
                && r.origin.y.is_finite()
                && r.size.width.is_finite()
                && r.size.height.is_finite(),
            "DLS-2 ({label}) — shadow-solve rect for id {raw} is NON-FINITE: {r:?}. \
             The Auto-track content floor resolved to Inf.",
            raw = id.raw().get(),
        );
    }
}

/// A grid child whose intrinsic WIDTH is `f32::INFINITY` in an `Auto`-max
/// column must NOT leak `Inf` into committed/shadow rects.
#[test]
fn grid_child_infinite_width_floor_is_finitized_in_auto_column() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = make_runtime(0x66_d1_01);
            let view = rt.scope_run(|| {
                Grid::new()
                    .columns(vec![GridTrack::Auto, GridTrack::Px(50.0)])
                    .rows(vec![GridTrack::Auto])
                    .child_at(
                        0,
                        0,
                        FloorBox {
                            w: f32::INFINITY,
                            h: 30.0,
                        },
                    )
                    .child_at(1, 0, FloorBox { w: 50.0, h: 30.0 })
            });

            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            assert_all_finite("inf-width", &mut rt, root);
        });
    });
}

/// The block-axis twin: an `f32::INFINITY` intrinsic HEIGHT in an `Auto`-max
/// row must likewise be finitized.
#[test]
fn grid_child_infinite_height_floor_is_finitized_in_auto_row() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let mut rt = make_runtime(0x66_d1_02);
            let view = rt.scope_run(|| {
                Grid::new()
                    .columns(vec![GridTrack::Px(50.0)])
                    .rows(vec![GridTrack::Auto, GridTrack::Px(40.0)])
                    .child_at(
                        0,
                        0,
                        FloorBox {
                            w: 30.0,
                            h: f32::INFINITY,
                        },
                    )
                    .child_at(0, 1, FloorBox { w: 30.0, h: 40.0 })
            });

            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            assert_all_finite("inf-height", &mut rt, root);
        });
    });
}
