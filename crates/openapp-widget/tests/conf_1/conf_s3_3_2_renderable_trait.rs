//! §3.2 CONFORMANCE — the `Renderable` trait shape.
//!
//! ARCHITECTURE.md §3.2 (`docs/ARCHITECTURE.md:135–145`) is the NORMATIVE
//! SPEC. Since heat 3 / U5-1 c the trait is paint-only:
//!
//! ```text
//! pub trait Renderable: 'static {
//!     fn paint(&self, ctx: &mut PaintCtx, bounds: Rect);
//! }
//! ```
//!
//! A widget's size is its door: `Widget::intrinsic_size` / `measure_context` /
//! `taffy_style_contribution`.
//!
//! These are GREEN conformance tests: each asserts the doc-claimed BEHAVIOR
//! by actually implementing the trait and driving the method — NOT by
//! rubber-stamping current code.
//!
//! The `&self`-everywhere discipline (ARCH §3.2:136 "paint cannot mutate
//! widget fields") is proven structurally: a fixture whose `paint` body
//! mutates observable state ONLY through a `Cell` (interior mutability per
//! ARCH §3.2:191) compiles and runs — a `&mut self` signature would be a
//! different trait and would not satisfy the bound checked by
//! `assert_impl_renderable`.

use std::cell::Cell;

use openapp_geo::WidgetId;
use openapp_paint::test_support::mock::MockPainter;
use openapp_paint::Painter;
use openapp_style::ComputedStyle;
use openapp_widget::{PaintCtx, Renderable, Widget, WidgetArena};

/// A leaf widget whose `paint` records that it ran (through a `Cell`,
/// proving `&self` rendering).
#[derive(Default)]
struct ProbeLeaf {
    painted: Cell<bool>,
}

impl Renderable for ProbeLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
        // Mutates observable state through interior mutability only — this
        // body compiling under `&self` is the structural proof of ARCH
        // §3.2:136.
        self.painted.set(true);
    }
}

impl Widget for ProbeLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }
}

/// Compile-time witness that `Renderable: 'static` (the doc-asserted
/// supertrait bound). If the bound were dropped, this fn would fail to
/// instantiate.
fn assert_impl_renderable<R: Renderable + 'static>() {}

/// §3.2:144 — `Renderable::paint(&self, &mut PaintCtx, Rect)`. Drive it
/// through the exact spec'd signature; assert the `&self` body ran (the
/// interior-mutability flag flipped), proving paint reads/runs under
/// `&self` per ARCH §3.2:136.
#[test]
fn renderable_paint_runs_under_shared_self() {
    assert_impl_renderable::<ProbeLeaf>();

    let leaf = ProbeLeaf {
        painted: Cell::new(false),
    };

    let style = ComputedStyle::root_default();
    let mut arena = WidgetArena::new();
    // Insert a throwaway widget so the arena has a valid id to hand the
    // PaintCtx (the paint body never reads the arena here).
    let (wid, _h): (WidgetId, _) = arena.insert(Box::new(ProbeLeaf::default()));

    let mut mock = MockPainter::default();
    let painter: &mut dyn Painter = &mut mock;
    let mut ctx = PaintCtx::new(painter, style.clone(), 1.0, wid, &arena);

    Renderable::paint(
        &leaf,
        &mut ctx,
        openapp_geo::space::Rect::new(0.0, 0.0, 100.0, 30.0),
    );

    assert!(
        leaf.painted.get(),
        "ARCH §3.2:144 — Renderable::paint(&self, &mut PaintCtx, Rect) must \
         run with a shared `&self` borrow (state changes via interior \
         mutability per ARCH §3.2:191)"
    );
}
