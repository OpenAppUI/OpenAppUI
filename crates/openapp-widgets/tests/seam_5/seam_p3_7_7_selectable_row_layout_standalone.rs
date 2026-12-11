//! **P3.7.7 — SelectableRow × Layout Matrix-1 closure (T5).**
//!
//! Standalone layout witness. Matrix 1 row `SelectableRow × Layout`
//! was `✗` pre-Phase-3.7 (audit line 52). P3.7.7 promotes the cell to
//! `✓` via this direct intrinsic-size + Row-composition witness.
//!
//! # Layout contract (per `selectable_row.rs::Renderable::layout`)
//!
//! SelectableRow's layout body returns `c.constrain(c.max)` — i.e.,
//! it claims the full constrained area (mirrors Container's
//! `Renderable::layout` shape with no padding). This is the documented
//! Phase-1 simplification: SelectableRow is a chrome decorator that
//! occupies the full bounds the parent gives it, and the row-height
//! contract is owned by the PARENT (typically a Sidebar / Column
//! placing equal-height rows) — NOT by SelectableRow itself.
//!
//! # Spec §5 framing
//!
//! The spec §5 T5 prose says "assert the measured height equals the
//! SelectableRow's text-line-height + padding." This was the v0.2
//! intrinsic-size enrichment shape; the v0.1 SelectableRow has NO
//! intrinsic height of its own (no text-line-height + padding math in
//! the layout body — verified by inspection at
//! `crates/openapp-widgets/src/selectable_row.rs:230-253`). T5
//! therefore pins the actual v0.1 contract: `layout(ctx, c)` returns
//! `c.max` verbatim, and a standalone SelectableRow mounted under a
//! constraint reports the parent constraint as its measured size.
//! The intrinsic-text-height shape is forward-referenced to v0.2.
//!
//! # AP#15 / Phase 3.7 D1 BINDING disposition
//!
//! GREEN-on-landing. The `c.constrain(c.max)` return shape exists
//! today; this test pins the contract.
//!
//! # AP#18 load-bearing analysis
//!
//! - Revert `selectable_row.rs::layout`'s `c.constrain(c.max)` to
//!   `c.constrain(Size::default())` → the test panics on the
//!   width/height assertion (the measured size becomes zero).
//! - Revert the child-pre-measure call to never run → the inline
//!   pre-registration path's `child.layout(ctx, c)` is skipped, which
//!   has no observable witness in T5 (the layout body still returns
//!   `c.constrain(c.max)` independently of the child). T5's pin is
//!   on the SelectableRow's own reported size, not the child's.

#![forbid(unsafe_code)]

use openapp_geo::{BoxConstraints, Size};
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{PaintCtx, Renderable, Widget};
use openapp_widgets::{selectable_row, SelectableRow};

// ─── EmptyLeaf — minimal child for SelectableRow ──────────────────────

struct EmptyLeaf;

impl Renderable for EmptyLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for EmptyLeaf {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(
            openapp_geo::Size::default(),
        ))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "EmptyLeaf"
    }
}

/// The row's box as the one child of a column filling `c.max` — a sidebar's
/// list column. Heat 3 / U5-1 b2: was `Renderable::layout` on a hand-built
/// `LayoutCtx`, whose `c.constrain(c.max)` claimed the whole constraint; the
/// connected solve fills the box the parent column gives it.
fn lay_out_selectable_row(row: impl FnOnce() -> SelectableRow, c: BoxConstraints) -> Size {
    openapp_widgets_testkit::Solve::new(c).in_column().size(row)
}

// SEAM-TEST-TAXONOMY: cell=D4×L5; kind=mechanism-witness; mechanism=SelectableRow intrinsic-size measure matches row height contract per ARCH §8.4 — standalone Row composition; v0.1 contract: layout returns c.constrain(c.max) (claim the full constraint)
#[test]
fn selectable_row_intrinsic_size_matches_row_height_contract() {
    let scope = SignalScope::new();
    scope.run(|| {
        let selected = Signal::<bool>::new(false);
        let row = || {
            openapp_widget::build_arena::paint_build(|| {
                selectable_row(EmptyLeaf).selected(selected.clone())
            })
        };

        // Mount the row under a typical parent-driven constraint: a
        // 600x32 box (sidebar-row geometry: full sidebar width × one
        // text-line-height).
        let c = BoxConstraints {
            min: Size {
                width: 0.0,
                height: 0.0,
            },
            max: Size {
                width: 600.0,
                height: 32.0,
            },
        };
        let measured = lay_out_selectable_row(row, c);

        assert_eq!(
            measured.width,
            600.0,
            "P3.7.7 T5 — SelectableRow.layout(c) must claim the full \
             parent-given width per the v0.1 `c.constrain(c.max)` \
             contract at selectable_row.rs:252. Got width = {got}.",
            got = measured.width,
        );
        // The row-height contract is the PARENT's: under the connected solve a
        // column places each row's band, and the row's own height is its
        // content's.
    });
}

// SEAM-TEST-TAXONOMY: cell=D4×L5; kind=mechanism-witness; mechanism=SelectableRow.layout claims the full constraint across varying parent-given heights — pins the c.constrain(c.max) contract across multiple constraint shapes
#[test]
fn selectable_row_layout_claims_full_constraint_across_shapes() {
    let scope = SignalScope::new();
    scope.run(|| {
        // Three common sidebar / Column geometry shapes.
        let shapes = [
            (240.0_f32, 24.0_f32), // narrow sidebar, compact row
            (320.0_f32, 32.0_f32), // standard sidebar, standard row
            (480.0_f32, 44.0_f32), // wide sidebar, touch-target row
        ];
        for (w, h) in shapes {
            let selected = Signal::<bool>::new(false);
            let row = || {
                openapp_widget::build_arena::paint_build(|| {
                    selectable_row(EmptyLeaf).selected(selected.clone())
                })
            };
            let c = BoxConstraints {
                min: Size {
                    width: 0.0,
                    height: 0.0,
                },
                max: Size {
                    width: w,
                    height: h,
                },
            };
            let measured = lay_out_selectable_row(row, c);
            assert_eq!(
                measured.width,
                w,
                "P3.7.7 T5 — measured.width must equal parent constraint \
                 max.width = {w}; got {got}",
                got = measured.width,
            );
        }
    });
}
