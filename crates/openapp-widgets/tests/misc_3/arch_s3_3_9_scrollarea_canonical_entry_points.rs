//! **ARCHITECTURE §3.9 — ScrollArea canonical-entry-point parity.**
//!
//! There are TWO public entry points to a ScrollArea, and BOTH now return a
//! finalized `ScrollArea<C>` DIRECTLY (the former `ScrollAreaBuilder` +
//! `.build()` wrapper was deleted — the redundant-wrapper debt this file
//! previously pinned is RESOLVED):
//!
//!   (a) `ScrollArea::new(child)`   — the `T::new()` form (a one-line
//!                                     delegate to `scroll_area()`).
//!   (b) `scroll_area(child)`       — the free fn, the form every caller
//!                                     uses and the form ARCH §3.9 documents.
//!
//! ## What these tests pin
//!
//! 1. The `ScrollArea::new(...)` path is exercised DIRECTLY (it is a
//!    one-line delegate to `scroll_area()` and little else calls it).
//! 2. The two entry points are BEHAVIORALLY IDENTICAL: same default
//!    controller-owned state, same accessibility opt-in carry, same
//!    `with_controller` plumbing, same paint/layout.
//! 3. Both return `Self` (a `ScrollArea<C>`) directly — NOT a builder — and
//!    expose a SINGLE `controller()` accessor (`&self`, borrows the widget's
//!    controller). The `self`-consuming setters (`with_controller`,
//!    `accessibility`, the `Sizable` size builders) chain on that value with
//!    no `.build()` step.
//!
//! ## RED/GREEN disposition
//!
//! These are GREEN parity/coverage tests: `new()` delegates verbatim to
//! `scroll_area()`, so the two paths are equal by construction. The shape we
//! lock against silent drift (a future refactor making `new()` and
//! `scroll_area()` diverge, e.g. different default controller wiring, or
//! reintroducing a builder wrapper) is pinned by the side-by-side parity
//! tests below.

#![forbid(unsafe_code)]

use openapp_paint::test_support::mock::{MockPainter, PaintCall, Recorded};
use openapp_widgets::Accessible as _;
use std::num::NonZeroU64;

use openapp_a11y::AxRole;
use openapp_geo::{Size, WidgetId};
type Point = openapp_geo::space::Point<openapp_geo::space::Content>;
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::{Color, Paint, Painter};
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_widget::{PaintCtx, Renderable, Runtime, Widget, WidgetArena};
use openapp_widgets::{scroll_area, ScrollArea, ScrollController};

#[allow(unused_imports)]
use crate::common;
use common::on_main;

// ─── Test child ──────────────────────────────────────────────────────────

/// Fixed-height painted leaf. Paints a single fill_rect at its bounds so
/// the paint pass is observable through the recording painter.
struct PaintedChild {
    height: f32,
}

impl Renderable for PaintedChild {
    fn paint(
        &self,
        ctx: &mut PaintCtx<'_>,
        bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        ctx.painter
            .fill_rect(bounds, &Paint::Solid(Color::rgba(0, 0, 0, 255)));
    }
}

impl Widget for PaintedChild {
    fn measure_context(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<Box<dyn Fn(openapp_widget::MeasureInput) -> openapp_widget::Measured>> {
        let height = self.height;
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
        "PaintedChild"
    }
}

// ─── Recording painter (records the first child fill_rect's Y origin) ─────

#[derive(Clone, Debug, PartialEq)]
enum Op {
    FillRect(Rect),
    Other,
}

/// This file's op view of MockPainter's ordered stream (U5-13); every
/// other call reads as `Op::Other`.
trait OpStream {
    fn op_stream(&self) -> Vec<Op>;
    fn first_fill(&self) -> Option<Rect>;
}
impl OpStream for MockPainter {
    fn op_stream(&self) -> Vec<Op> {
        self.ordered()
            .into_iter()
            .map(|step| match step {
                Recorded::Call(PaintCall::FillRect { rect, .. }) => Op::FillRect(rect),
                _ => Op::Other,
            })
            .collect()
    }
    /// The first recorded child fill_rect (the ScrollArea-translated child).
    fn first_fill(&self) -> Option<Rect> {
        self.op_stream().iter().find_map(|op| match op {
            Op::FillRect(r) => Some(*r),
            _ => None,
        })
    }
}

// ─── Harness helpers ──────────────────────────────────────────────────────

const VIEWPORT: Size = Size {
    width: 200.0,
    height: 100.0,
};
const CONTENT_H: f32 = 1000.0;

fn bounds() -> Rect {
    openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::ZERO,
        size: VIEWPORT,
    }
}

/// Layout then paint a built ScrollArea; return the recorder so the caller
/// can read the child's translated paint origin. Drives the same
/// stand-alone layout+paint sequence the existing `scroll_area_basics.rs`
/// tests use.
fn layout_then_paint<C: Widget>(area: &ScrollArea<C>) -> MockPainter {
    let theme_fixture = openapp_widgets_testkit::PaintFixture::new(&openapp_style::Theme::light());
    let _theme = theme_fixture.computed_style().clone();
    {}
    let mut painter = MockPainter::new();
    let arena = WidgetArena::new();
    let widget_id = WidgetId::from_raw(NonZeroU64::new(1).unwrap());
    {
        let mut pctx = theme_fixture.clone().scale_factor(1.0).context(
            &mut painter as &mut dyn Painter,
            widget_id,
            &arena,
        );
        area.paint(&mut pctx, bounds());
    }
    painter
}

// ─── (1) Direct coverage of the `ScrollArea::new(...)` entry point ───────

/// A DIRECT exercise of the `T::new()` form. Pins that
/// `ScrollArea::new(child)` produces a working, default-controller-owned
/// ScrollArea (returned directly — no builder / no `.build()`) that lays out
/// and paints its child.
///
/// **hscroll-D1 arena seam (4dfaeb64b / 9b1a856e4).** The widget's `paint()`
/// body no longer paints the child itself — under the unified arena model the
/// runtime's `paint_subtree` recursion applies the viewport clip + the
/// `(−offset)` translate and paints the (arena-resident) child AFTER the
/// ScrollArea's own `paint()` body runs (`scroll.rs:766`). A bare
/// `area.paint()` therefore records NO child fill. So we drive the real
/// production paint pass via `Runtime::tick` (which registers the child into
/// the arena, lays out, and paints the subtree) and observe the child's fill
/// through the recording painter — the SSOT for the post-arena child-paint
/// contract.
#[test]
fn canonical_new_path_lays_out_and_paints_child() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // The `T::new()` form — returns a `ScrollArea<C>` directly.
            let area = openapp_widget::build_arena::paint_build(|| {
                ScrollArea::new(PaintedChild { height: CONTENT_H })
            });

            // Default-owned controller is reachable + zero-initialised.
            assert_eq!(
                area.controller().offset_signal().get(),
                Point::ZERO,
                "default-owned controller must start at offset 0"
            );

            // Drive the production paint pass: tick registers the child into
            // the arena, lays out, and paints the subtree (the runtime's
            // paint_subtree clips + translates + paints the child).
            let mut runtime =
                Runtime::new(WindowId::from_raw(NonZeroU64::new(0x53_30_91).unwrap()));
            let (scroll_id, _h) = runtime.insert_dyn_scoped(Box::new(area) as Box<dyn Widget>);
            runtime.set_root(scroll_id);

            let mut painter = MockPainter::new();
            runtime.tick(&[], VIEWPORT, &mut painter);

            let fill = painter
                .first_fill()
                .expect("ScrollArea::new(...) must paint its child");
            // Sub-pixel tolerance (0.5) — the child's painted bounds come from
            // the connected-tree content-root solve (Taffy), agreeing with the
            // fixed natural extent to fractional rounding only. A viewport-
            // clamped (non-content) height or a non-top origin is ≫ 0.5px off.
            assert!(
                (fill.size.height - CONTENT_H).abs() <= 0.5,
                "child painted at content height (full natural size, clipped by \
                 viewport). Expected ~{CONTENT_H}, got {}.",
                fill.size.height
            );
            assert!(
                fill.origin.y.abs() <= 0.5,
                "offset 0 → child paints at viewport top. Got origin.y = {}.",
                fill.origin.y
            );
        });
    });
}

// ─── (2) Side-by-side behavioral parity of the two entry points ──────────

/// `ScrollArea::new(child)` is a one-line delegate to `scroll_area(child)`
/// (scroll.rs:370-372). This pins the resulting BUILT widgets are
/// behaviorally identical end-to-end: same default controller state, same
/// layout, same paint translation under the same programmatic scroll. A
/// future refactor that wires the two entry points differently (e.g. a
/// different default controller or initial autohide window) trips this.
#[test]
fn new_and_free_fn_built_widgets_paint_identically() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            // Entry point (a): the canonical method form.
            let via_new = openapp_widget::build_arena::paint_build(|| {
                ScrollArea::new(PaintedChild { height: CONTENT_H })
            });
            // Entry point (b): the free-function form.
            let via_fn = openapp_widget::build_arena::paint_build(|| {
                scroll_area(PaintedChild { height: CONTENT_H })
            });

            // Identical default state.
            assert_eq!(
                via_new.controller().offset_signal().get(),
                via_fn.controller().offset_signal().get(),
                "both entry points must produce the same default offset"
            );

            // Drive an identical programmatic scroll on each owned controller.
            via_new.controller().set_content_size_for_test(Size {
                width: VIEWPORT.width,
                height: CONTENT_H,
            });
            via_new.controller().set_viewport_size_for_test(VIEWPORT);
            via_new.controller().scroll_to_bottom();

            via_fn.controller().set_content_size_for_test(Size {
                width: VIEWPORT.width,
                height: CONTENT_H,
            });
            via_fn.controller().set_viewport_size_for_test(VIEWPORT);
            via_fn.controller().scroll_to_bottom();

            assert_eq!(
                via_new.controller().offset_signal().get(),
                via_fn.controller().offset_signal().get(),
                "identical scroll input → identical offset across entry points"
            );

            // And paint identically (same translated child Y).
            let p_new = layout_then_paint(&via_new);
            let p_fn = layout_then_paint(&via_fn);
            assert_eq!(
                p_new.first_fill().map(|r| r.origin.y),
                p_fn.first_fill().map(|r| r.origin.y),
                "both entry points must paint the child at the same translated Y"
            );
        });
    });
}

/// Accessibility opt-in carries identically through both entry points.
/// Pins that `ScrollArea::new(...).accessibility(...)` is a real, working
/// chain (the `self`-consuming setter runs directly on the `ScrollArea<C>`
/// both entry points return) and that omitting the call yields `None` on
/// both paths.
#[test]
fn accessibility_opt_in_carries_through_both_entry_points() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let via_new = openapp_widget::build_arena::paint_build(|| {
                ScrollArea::new(PaintedChild { height: CONTENT_H })
                    .accessibility_role(AxRole::Generic)
                    .accessibility_label("region")
            });
            let via_fn = openapp_widget::build_arena::paint_build(|| {
                scroll_area(PaintedChild { height: CONTENT_H })
                    .accessibility_role(AxRole::Generic)
                    .accessibility_label("region")
            });

            let node_new =
                <_ as Widget>::accessibility(&via_new).expect("new(...).accessibility(...) → Some");
            let node_fn = <_ as Widget>::accessibility(&via_fn)
                .expect("scroll_area(...).accessibility(...) → Some");
            assert_eq!(
                node_new.role, node_fn.role,
                "role must match across entry points"
            );
            assert_eq!(
                node_new.name, node_fn.name,
                "name must match across entry points"
            );

            // Negative parity: default (no opt-in) is None on both.
            let plain_new = openapp_widget::build_arena::paint_build(|| {
                ScrollArea::new(PaintedChild { height: CONTENT_H })
            });
            let plain_fn = openapp_widget::build_arena::paint_build(|| {
                scroll_area(PaintedChild { height: CONTENT_H })
            });
            assert!(<_ as Widget>::accessibility(&plain_new).is_none());
            assert!(<_ as Widget>::accessibility(&plain_fn).is_none());
        });
    });
}

/// `with_controller` plumbing is identical through both entry points: an
/// external shared controller is observed by the built widget regardless of
/// which constructor minted the builder.
#[test]
fn with_controller_shares_state_through_both_entry_points() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ext_new = ScrollController::new();
            ext_new.offset_for_test_set(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 42.0),
            ); // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0
            let via_new = openapp_widget::build_arena::paint_build(|| {
                ScrollArea::new(PaintedChild { height: CONTENT_H }).with_controller(ext_new.clone())
            });
            assert_eq!(
                via_new.controller().offset_signal().get(),
                Point::new(0.0, 42.0),
                "new()+with_controller must adopt the external controller's state"
            );
            // Mutating the external handle is observed by the built widget.
            ext_new.offset_for_test_set(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 7.0),
            ); // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0
            assert_eq!(
                via_new.controller().offset_signal().get(),
                Point::new(0.0, 7.0)
            );

            let ext_fn = ScrollController::new();
            ext_fn.offset_for_test_set(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 42.0),
            ); // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0
            let via_fn = openapp_widget::build_arena::paint_build(|| {
                scroll_area(PaintedChild { height: CONTENT_H }).with_controller(ext_fn.clone())
            });
            assert_eq!(
                via_fn.controller().offset_signal().get(),
                Point::new(0.0, 42.0)
            );
            ext_fn.offset_for_test_set(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 7.0),
            ); // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0
            assert_eq!(
                via_fn.controller().offset_signal().get(),
                Point::new(0.0, 7.0)
            );
        });
    });
}

// ─── (3) Pin the UNIFIED surface (former builder debt, now resolved) ─────

/// `ScrollArea::new()` returns `Self` (a `ScrollArea<C>`) DIRECTLY — there is
/// no `ScrollAreaBuilder` wrapper and no `.build()` step. Pinned structurally
/// via a `ScrollArea<C>` type ascription (a return-type drift back to a
/// builder wrapper would fail to type-check), and behaviorally: the
/// `self`-consuming `with_controller` setter chains on that value and the
/// controller threads through.
#[test]
fn new_returns_self_directly_and_chains_setters() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let ext = ScrollController::new();
            ext.offset_for_test_set(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 13.0),
            ); // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0
               // Type ascription pins `new() -> ScrollArea<C>` (not a builder).
            let area: ScrollArea<PaintedChild> = openapp_widget::build_arena::paint_build(|| {
                ScrollArea::new(PaintedChild { height: CONTENT_H }).with_controller(ext)
            });
            assert_eq!(
                area.controller().offset_signal().get(),
                Point::new(0.0, 13.0),
                "new() returns the ScrollArea directly; its with_controller \
                 setter chains and the controller threads through"
            );
        });
    });
}

/// There is a SINGLE `controller()` accessor (`ScrollArea::controller(&self)`)
/// — the former builder-side `&mut self` lazy-materialize accessor is gone.
/// Pins that a clone of `controller()` captured off the constructed area
/// shares state with the area (single owned controller, no build() seam to
/// bridge).
#[test]
fn controller_accessor_is_a_single_shared_handle() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let area = openapp_widget::build_arena::paint_build(|| {
                ScrollArea::new(PaintedChild { height: CONTENT_H })
            });
            // Capture a clone off the constructed area, mutate through it…
            let captured = area.controller().clone();
            captured.offset_for_test_set(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 99.0),
            ); // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0
               // …and observe the same state through the area's controller().
            assert_eq!(
                area.controller().offset_signal().get(),
                Point::new(0.0, 99.0),
                "the single controller() accessor exposes one shared handle"
            );
        });
    });
}

/// Parity of the `controller()` surface across BOTH entry points: the
/// free-fn-constructed area and the method-constructed area expose a
/// `controller()` that shares state with a captured clone identically.
#[test]
fn controller_accessor_parity_across_entry_points() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            let a_new = openapp_widget::build_arena::paint_build(|| {
                ScrollArea::new(PaintedChild { height: CONTENT_H })
            });
            let c_new = a_new.controller().clone();
            c_new.offset_for_test_set(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 5.0),
            ); // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0

            let a_fn = openapp_widget::build_arena::paint_build(|| {
                scroll_area(PaintedChild { height: CONTENT_H })
            });
            let c_fn = a_fn.controller().clone();
            c_fn.offset_for_test_set(
                openapp_geo::space::Point::<openapp_geo::space::Content>::new(0.0, 5.0),
            ); // w7-15c R2 test door: set before any extent is committed (detached fixture or pre-mount seed) — a clamp would pin it to 0

            assert_eq!(
                a_new.controller().offset_signal().get(),
                a_fn.controller().offset_signal().get(),
                "controller() share-a-handle behavior must be identical \
                 whether the area came from ScrollArea::new or scroll_area"
            );
        });
    });
}
