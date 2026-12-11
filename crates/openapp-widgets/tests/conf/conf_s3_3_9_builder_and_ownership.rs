//! §3.9 ScrollArea — CONFORMANCE: struct/builder surface + controller
//! ownership.
//!
//! NORMATIVE SPEC: `docs/ARCHITECTURE.md` §3.9 (lines 1101-1162). These
//! tests assert the DOC-CLAIMED contract, NOT current code behavior. A
//! doc-asserted clause the code lacks => RED; conformance => GREEN with a
//! real assertion of the doc behavior.
//!
//! Clauses pinned here (ARCH §3.9):
//!
//! - `pub fn scroll_area<C: Widget>(child: C) -> ScrollArea<C>;`
//!   free-function constructor — returns the finalized `ScrollArea<C>`
//!   directly (no builder, no `.build()`).
//! - `ScrollArea::with_controller(self, ScrollController) -> Self`
//!   "Pass an external `ScrollController` for multi-area-shared-scroll
//!   scenarios. Default: ScrollArea owns its controller."
//! - "ScrollArea owns its controller by default."
//!
//! All GREEN against `crates/openapp-widgets/src/scroll.rs` (`scroll_area`,
//! `with_controller`, `ScrollController::default()` — owns-by-default).

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{BoxConstraints, Size};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget};
use openapp_widgets::{scroll_area, ScrollArea, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

/// Minimal leaf child so the ScrollArea has something to host.
struct FixedChild {
    h: f32,
}
impl Renderable for FixedChild {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FixedChild {
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let height = self.h;
        Some(Box::new(move |input| {
            openapp_widget::Measured::new(Size {
                width: input.width.unwrap_or(0.0),
                height,
            })
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FixedChild"
    }
}

/// Leaf reporting a FIXED natural extent verbatim (ignores its constraints),
/// so the connected-tree `MaxContent × MaxContent` content-root solve yields
/// a deterministic `content_size` independent of font shaping / infinite
/// constraint maxima. Mirrors `BigLeaf` in `hscroll_d1_wheel_2d_input.rs`.
struct NaturalLeaf {
    natural: Size,
}
impl Renderable for NaturalLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for NaturalLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(self.natural))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "NaturalLeaf"
    }
}

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 100.0,
};

/// A throwaway raster painter so `Runtime::tick`'s paint pass has a real
/// surface. We inspect the controller's `content_size`, not pixels. Mirrors
/// the `fresh_painter()` SSOT in `hscroll_d1_wheel_2d_input.rs`.
fn fresh_painter() -> openapp_paint::SkiaPainter<'static> {
    let info =
        skia_safe::ImageInfo::new_n32_premul((VIEWPORT.width as i32, VIEWPORT.height as i32), None);
    let mut surface = skia_safe::surfaces::raster(&info, None, None).expect("alloc surface");
    surface
        .canvas()
        .clear(skia_safe::Color::from_argb(255, 255, 255, 255));
    openapp_paint::test_support::build_test_painter(surface)
}

/// §3.9: `scroll_area(child)` is the free-function constructor and it
/// returns a finalized `ScrollArea<C>` DIRECTLY (no builder, no `.build()`).
/// Pinned structurally: the returned value is bound to a `ScrollArea<C>`
/// typed local, so a return-type drift compile-fails. The bound value is
/// immediately usable as a `Widget` (it need not be finalized).
#[test]
fn scroll_area_free_fn_returns_a_scroll_area() {
    on_main(|| {
        // Type ascription pins the return type. If `scroll_area` ever
        // reintroduced a builder wrapper (return-type drift), this binding
        // would fail to type-check.
        let area: ScrollArea<FixedChild> =
            openapp_widget::build_arena::detached_build(|| scroll_area(FixedChild { h: 1000.0 }));
        // It is a real Widget already — no `.build()` step.
        assert_eq!(<_ as Widget>::type_name(&area), "ScrollArea");
    });
}

/// §3.9 lines 1107-1108 + 1124-1125: "owns its controller by default."
/// With no `with_controller(...)` call, the built area exposes a usable,
/// independently-addressable controller (writes round-trip).
#[test]
fn scroll_area_owns_its_controller_by_default() {
    on_main(|| {
        let area =
            openapp_widget::build_arena::detached_build(|| scroll_area(FixedChild { h: 5000.0 }));
        // The owned controller is live: a write round-trips through it.
        area.controller().set_content_size_for_test(Size {
            width: 100.0,
            height: 5000.0,
        });
        assert_eq!(
            area.controller().content_size_signal().get(),
            Size {
                width: 100.0,
                height: 5000.0,
            },
            "§3.9: a default ScrollArea must OWN a live controller (no \
             external one supplied) — writes through controller() must \
             round-trip."
        );
    });
}

/// §3.9 lines 1116-1119: `with_controller` accepts an EXTERNAL
/// `ScrollController` for multi-area-shared-scroll. The supplied
/// controller's prior state must survive the builder hand-off, and the
/// built area must observe through THAT controller (shared identity).
#[test]
fn with_controller_installs_external_controller_for_shared_scroll() {
    on_main(|| {
        let external = ScrollController::new();
        external.offset_for_test_set(
            openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 42.0),
        ); // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0

        let area = openapp_widget::build_arena::detached_build(|| {
            scroll_area(FixedChild { h: 1000.0 }).with_controller(external.clone())
        });

        // Prior state survived the hand-off.
        assert_eq!(
            area.controller().offset_signal().get().y,
            42.0,
            "§3.9: with_controller must install the EXTERNAL controller — \
             its prior offset.y=42 must survive the builder hand-off."
        );

        // Shared identity: a write through the caller's `external` handle
        // is observed through the area's controller() — the
        // multi-area-shared-scroll contract.
        external.offset_for_test_set(
            openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 99.0),
        ); // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0
        assert_eq!(
            area.controller().offset_signal().get().y,
            99.0,
            "§3.9: a ScrollArea built with_controller must SHARE the \
             external controller (multi-area-shared-scroll) — a write \
             through the external handle is observed through the area."
        );
    });
}

/// §3.9: `scroll_area(child)` yields a renderable widget directly (no
/// builder / no `.build()` step). Pinned by exercising the resulting widget
/// through the `Widget`/`Renderable` surface (it lays out viewport-clamped
/// + flows the child's natural extent into `content_size`).
///
/// **hscroll-D1 arena seam (4dfaeb64b / 9b1a856e4).** The `content_size`
/// write moved off `layout()`: the widget's `layout()` body now only
/// `c.constrain(c.max)` (the viewport = the clip box, NOT the content), and
/// the SA32 in-layout `__lay_out_children` pre-measure that used to write
/// `content_size` is RETIRED (`scroll.rs:1516`). Under the connected arena
/// the inner content is solved as a SEPARATE `MaxContent × MaxContent` root
/// and its solved extent is committed ONCE per pass by
/// `commit_scroll_content_size` during the arena commit walk — never by a
/// bare `area.layout()`. So we still assert the `layout()` viewport contract
/// directly (unchanged), but drive the production `Runtime` pass to prove the
/// built area's `content_size` is genuinely SOLVED + flowed into its
/// controller (the SSOT established by `hscroll_d1_wheel_2d_input.rs` +
/// `par_p415_scrollarea_content_root_parity.rs`).
#[test]
fn scroll_area_is_a_renderable_scroll_area() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // ── (1) `layout()` returns the viewport (parent max), NOT the
            //        content height. This contract is unchanged; assert it
            //        directly on a standalone area. ──
            // Heat 3 / U5-1 b2: solved as the one child of a column filling
            // VIEWPORT (the connected solve; was `Renderable::layout` on a
            // hand-built `LayoutCtx`): the area takes the box, not its content.
            let area = || scroll_area(FixedChild { h: 5000.0 });
            {
                let viewport = openapp_widgets_testkit::Solve::new(BoxConstraints {
                    min: Size::default(),
                    max: VIEWPORT,
                })
                .in_column()
                .size(area);
                assert_eq!(
                    viewport, VIEWPORT,
                    "§3.9: built ScrollArea must be a real Renderable — its \
                     layout returns the viewport (parent max), not the content \
                     height."
                );
            }

            // ── (2) The built area flows the child's natural height into
            //        `content_size` via the production arena pass. ──
            let controller = ScrollController::new();
            let observer = controller.clone();
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x53_30_09).unwrap()));
            let area2 = runtime.scope_run(|| {
                scroll_area(NaturalLeaf {
                    natural: Size {
                        width: VIEWPORT.width,
                        height: 5000.0,
                    },
                })
                .with_controller(controller)
            });

            let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area2) as Box<dyn Widget>);
            runtime.set_root(scroll_id);
            {
                let mut p = fresh_painter();
                runtime.tick(&[], VIEWPORT, &mut p);
            }

            // Tolerance (sub-pixel) mirrors the SSOT parity witness's
            // `TOLERANCE_PX = 0.5`: the MaxContent content-root solve resolves
            // the same fixed natural extent the leaf reports, agreeing to
            // fractional rounding only. A dropped content root or a
            // viewport-clamped (non-content) value is ≫ 0.5px off.
            let got_h = observer.content_size_signal().get().height;
            assert!(
                (got_h - 5000.0).abs() <= 0.5,
                "§3.9: a built ScrollArea must flow the child's natural height \
                 (5000) into content_size (now committed by the arena commit \
                 walk's commit_scroll_content_size, not by layout()). Got {got_h}."
            );
        });
    });
}
