//! ╔══════════════════════════════════════════════════════════════════╗
//! ║ Phase 6.6 AIRTIGHT (coverage) — shadow min/max COMPOSITION arms +   ║
//! ║ the full-bleed `Percent(1.0)` child sizing.                         ║
//! ║                                                                    ║
//! ║ These witnesses cover the REACHABLE arms of                         ║
//! ║ `ShadowTree::style_from_contribution` that the existing Phase 6.6   ║
//! ║ behavioral seams in `openapp-widget`'s own test surface never       ║
//! ║ exercise — the per-axis `min_size` / `max_size` STAMP +             ║
//! ║ `compose_min_floor` COMPOSITION in:                                  ║
//! ║   * the `C::StructuralContainer` (SWEEP-01) arm — shadow.rs         ║
//! ║     ~1694-1704 (`ls.min_width` / `min_height` via `compose_min_floor`║
//! ║     + `ls.max_width` / `max_height` via `dim_to_taffy`); and         ║
//! ║   * the `C::ScrollViewport` (A7) arm — shadow.rs ~1843-1855          ║
//! ║     (the same four overlay-min/max writes on the viewport node).     ║
//! ║ Plus the `None`-arm full-bleed `Percent(1.0) × Percent(1.0)` child   ║
//! ║ size override (shadow.rs ~837-840), the path a `SelectableRow`'s     ║
//! ║ no-hook content leaf takes to fill the row.                          ║
//! ║                                                                    ║
//! ║ BAND-AID-IMMUNE: every observable is a SOLVED absolute `Rect` from   ║
//! ║ the production `WidgetBounds` sidecar (`bounds_for_test_support`) —  ║
//! ║ the very rects paint + hit-test consume — never a return value,      ║
//! ║ trace, or source grep. Each fixture is engineered so the min/max     ║
//! ║ clamp (or the full-bleed fill) moves the solved box by ≥ 60 px from  ║
//! ║ the un-clamped value, so a 0.5-px EPS window admits no real          ║
//! ║ regression. Dropping the corresponding overlay-stamp line reverts    ║
//! ║ each clamp → the assertion goes RED.                                 ║
//! ║                                                                    ║
//! ║ NO production edits. DO NOT delete / `#[ignore]` / weaken EPS /      ║
//! ║ fixtures / assertions.                                               ║
//! ╚══════════════════════════════════════════════════════════════════╝
//!
//! Run (single named target — never a workspace sweep):
//! ```text
//! cargo test -p openapp-widget --features __test-support \
//!   --test cov_p66_shadow_minmax_compose_and_fullbleed
//! ```

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_layout::AlignItems;
use openapp_platform::WindowId;
use openapp_signals::SignalScope;
use openapp_style::Dimension;
use openapp_widget::{PaintCtx, Renderable, Runtime, Sizable, Widget};
use openapp_widgets::{column, row, scroll_area, selectable_row, stack};

// ── Singleton worker (thread-affinity routing for the signals runtime) ──
// The `openapp-signals` runtime is main-thread-pinned (panics on a fresh cargo
// OS thread); funnel every test body through ONE long-lived worker thread so
// the runtime always sees the SAME thread, exactly as the sibling
// `seam_p66_grid_content_floor_finite` witness does.

use openapp_widgets_testkit::on_main;

/// Tolerance for floating-point `Rect` comparisons (logical px). Every fixture
/// is even-integral by construction, so a 0.5-px window never admits a real
/// regression: every signal pinned here diverges by ≥ 60 px from the un-clamped
/// (bug) geometry.
const EPS: f32 = 0.5;

/// A viewport STRICTLY larger than every declared box on both axes, so a
/// dropped clamp (box reverts to FILL / grow-fill / natural) is unmistakable.
const VIEW: Size = Size {
    width: 600.0,
    height: 500.0,
};

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(
        NonZeroU64::new(seed).expect("non-zero window seed"),
    ))
}

/// A measure-context leaf reporting a fixed intrinsic `w × h` at any proposed
/// width (the `Text`/`Button`-shaped content-sized-leaf contract). Used as the
/// small in-flow content whose container's declared min/max must override.
struct MeasureBox {
    w: f32,
    h: f32,
}

impl Renderable for MeasureBox {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for MeasureBox {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "MeasureBox"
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

/// A no-hook custom `Renderable` LEAF — NO `measure_context`, NO
/// `taffy_style_contribution`, NO `IntrinsicLeaf`. Reports its size only via
/// `Renderable::layout()`. As the content of a full-bleed `SelectableRow` it
/// drives the reconcile loop's `None`-arm full-bleed `Percent(1.0)` size
/// override (shadow.rs ~837-840): the child fills the row regardless of its
/// own reported `w × h`.
struct BareBox {
    w: f32,
    h: f32,
}

impl Renderable for BareBox {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _r: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}

impl Widget for BareBox {
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::new(Size {
            width: self.w,
            height: self.h,
        }))
    }
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "BareBox"
    }
}

/// Pre-order traversal of every reachable `WidgetId`.
fn collect_descendants_preorder(rt: &Runtime, root: WidgetId, out: &mut Vec<WidgetId>) {
    out.push(root);
    let mut child_ids: Vec<WidgetId> = Vec::new();
    if let Some(widget) = rt.arena().get(root) {
        widget.children(&mut child_ids);
    }
    for child_id in child_ids {
        collect_descendants_preorder(rt, child_id, out);
    }
}

/// Find the single child node carrying `type_name`. Panics unless exactly one
/// (a precondition failure, not the size observable).
fn single_node_of_type(rt: &Runtime, root: WidgetId, type_name: &str) -> WidgetId {
    let mut all_ids: Vec<WidgetId> = Vec::new();
    collect_descendants_preorder(rt, root, &mut all_ids);
    let matches: Vec<WidgetId> = all_ids
        .into_iter()
        .filter(|id| {
            rt.arena()
                .get(*id)
                .map(|w| w.type_name() == type_name)
                .unwrap_or(false)
        })
        .collect();
    assert_eq!(
        matches.len(),
        1,
        "p66 min/max-compose cov — expected exactly one `{type_name}` node; found \
         {n}. (Precondition failure.)",
        n = matches.len(),
    );
    matches[0]
}

/// Read a widget's resolved ABSOLUTE rect from the production `WidgetBounds`
/// sidecar. A missing entry is a PRECONDITION failure (the solve never reached
/// the node), not the size observable.
fn bounds_of(rt: &Runtime, id: WidgetId, label: &str) -> Rect {
    rt.bounds_for_test_support().get(id).unwrap_or_else(|| {
        panic!(
            "p66 min/max-compose cov — node `{label}` (id {raw}) has NO entry in \
             the WidgetBounds sidecar after Runtime::layout(...). The connected \
             solve did not reach this widget (precondition failure).",
            raw = id.raw().get(),
        )
    })
}

// ─────────────────────────────────────────────────────────────────────────
// (A) C::ScrollViewport — declared min/max COMPOSE onto the viewport node.
// ─────────────────────────────────────────────────────────────────────────

/// A ROOT `ScrollArea` declaring `.height(120).min_height(300)` must solve to
/// HEIGHT ≈ 300: the declared definite height (120) is FLOORED by the overlay
/// `min_size.height` (300) the `C::ScrollViewport` arm composes onto the
/// viewport node (shadow.rs ~1847-1849, `compose_min_floor`). Width is the
/// root viewport-fill (600).
///
/// Band-aid-immunity: pins height≈300, strictly ABOVE the declared 120.
/// Dropping the `ls.min_height` compose leaves the viewport at the declared 120.
#[test]
fn scrollviewport_min_height_floors_declared_height() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const DECLARED_H: f32 = 120.0;
            const MIN_H: f32 = 300.0;

            let mut rt = make_runtime(0x66_cc_01);
            let area = rt.scope_run(|| {
                scroll_area(MeasureBox { w: 120.0, h: 50.0 })
                    .height(DECLARED_H)
                    .min_height(Dimension::Px(MIN_H))
            });

            let (root, _h) = rt.insert_dyn_scoped(Box::new(area));
            rt.set_root(root);
            rt.layout(VIEW);

            let rect = bounds_of(&rt, root, "sv-min-height-root");
            assert!(
                (rect.size.height - MIN_H).abs() <= EPS,
                "C::ScrollViewport min_height — a ScrollArea declaring \
                 .height({DECLARED_H}).min_height({MIN_H}) must FLOOR to {MIN_H} (the \
                 overlay min composed onto the viewport node), NOT the declared \
                 {DECLARED_H}. A measured {DECLARED_H} means the ls.min_height \
                 compose was dropped. rect = {rect:?}",
            );
            assert!(
                rect.size.height > DECLARED_H + EPS,
                "C::ScrollViewport min_height (non-vacuous) — the floored height \
                 ({h}) must be strictly above the declared {DECLARED_H}. rect = {rect:?}",
                h = rect.size.height,
            );
        });
    });
}

/// A ROOT `ScrollArea` declaring `.max_height(200)` (no definite height) must
/// solve to HEIGHT ≈ 200: the root viewport-fill base size (500) is CAPPED by
/// the overlay `max_size.height` (200) the arm composes (shadow.rs ~1854-1855,
/// `dim_to_taffy`).
///
/// Band-aid-immunity: pins height≈200, strictly BELOW the 500 viewport-fill.
/// Dropping the `ls.max_height` compose leaves the viewport at the 500 fill.
#[test]
fn scrollviewport_max_height_caps_viewport_fill() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const MAX_H: f32 = 200.0;

            let mut rt = make_runtime(0x66_cc_02);
            let area = rt.scope_run(|| {
                scroll_area(MeasureBox { w: 120.0, h: 50.0 }).max_height(Dimension::Px(MAX_H))
            });

            let (root, _h) = rt.insert_dyn_scoped(Box::new(area));
            rt.set_root(root);
            rt.layout(VIEW);

            let rect = bounds_of(&rt, root, "sv-max-height-root");
            assert!(
                (rect.size.height - MAX_H).abs() <= EPS,
                "C::ScrollViewport max_height — a root ScrollArea declaring \
                 .max_height({MAX_H}) must CAP the {vh}-px viewport-fill to {MAX_H}, \
                 NOT keep the full {vh}. A measured {vh} means the ls.max_height \
                 compose was dropped. rect = {rect:?}",
                vh = VIEW.height,
            );
            assert!(
                rect.size.height + EPS < VIEW.height,
                "C::ScrollViewport max_height (non-vacuous) — the capped height \
                 ({h}) must be strictly below the {vh}-px viewport. rect = {rect:?}",
                h = rect.size.height,
                vh = VIEW.height,
            );
        });
    });
}

/// A `ScrollArea` in a `Row` declaring `.min_width(400).max_width(450)` on the
/// parent's MAIN axis (X) must solve its WIDTH into `[400, 450]` — the overlay
/// `min_size.width` floor (shadow.rs ~1843-1845, `compose_min_floor`) wins over
/// the natural ~50-px content + the grow-fill is bounded by `max_size.width`
/// (~1851-1852, `dim_to_taffy`). The min binds here (400 > the ~540 grow-fill is
/// itself capped by 450), so the observable lands at the min/max band.
///
/// Band-aid-immunity: pins width into [400, 450], strictly above the ~50-px
/// natural content. Dropping the min compose collapses the width toward the
/// content; dropping the max compose lets it grow past 450 toward the 540
/// grow-fill.
#[test]
fn scrollviewport_min_max_width_clamp_band() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const MIN_W: f32 = 400.0;
            const MAX_W: f32 = 450.0;
            const SIBLING_W: f32 = 60.0;

            let mut rt = make_runtime(0x66_cc_03);
            let area = rt.scope_run(|| {
                scroll_area(MeasureBox { w: 50.0, h: 50.0 })
                    .min_width(Dimension::Px(MIN_W))
                    .max_width(Dimension::Px(MAX_W))
            });
            let view = rt.scope_run(|| {
                row()
                    .align(AlignItems::Start)
                    .child(area)
                    .child(MeasureBox {
                        w: SIBLING_W,
                        h: 60.0,
                    })
            });

            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            let sv_id = single_node_of_type(&rt, root, "ScrollArea");
            let rect = bounds_of(&rt, sv_id, "sv-minmax-width");
            assert!(
                rect.size.width >= MIN_W - EPS,
                "C::ScrollViewport min_width — the viewport width ({w}) must be \
                 FLOORED at {MIN_W} (the overlay min composed onto the node), NOT \
                 collapse toward the ~50-px content. rect = {rect:?}",
                w = rect.size.width,
            );
            assert!(
                rect.size.width <= MAX_W + EPS,
                "C::ScrollViewport max_width — the viewport width ({w}) must be \
                 CAPPED at {MAX_W} (the overlay max composed onto the node), NOT \
                 grow past it toward the row's free main-axis space. rect = {rect:?}",
                w = rect.size.width,
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (B) C::StructuralContainer (SWEEP-01) — declared min/max COMPOSE onto a
//     structural container's own node.
// ─────────────────────────────────────────────────────────────────────────

/// A ROOT `Stack` (a `StructuralContainer`, `own_size: None`) declaring
/// `.max_width(150).max_height(120)` must solve its OWN box to ≈150×120: the
/// viewport-fill base size (600×500) is CAPPED on BOTH axes by the overlay
/// `max_size` the `C::StructuralContainer` arm composes (shadow.rs ~1700-1704,
/// `dim_to_taffy`).
///
/// Band-aid-immunity: pins both axes strictly below the viewport. Dropping the
/// `ls.max_*` compose leaves the Stack at the 600×500 viewport-fill.
#[test]
fn structural_container_max_size_caps_both_axes() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const MAX_W: f32 = 150.0;
            const MAX_H: f32 = 120.0;

            let mut rt = make_runtime(0x66_cc_04);
            let view = rt.scope_run(|| {
                stack()
                    .child(MeasureBox { w: 40.0, h: 30.0 })
                    .max_width(Dimension::Px(MAX_W))
                    .max_height(Dimension::Px(MAX_H))
            });

            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            let rect = bounds_of(&rt, root, "sc-max-both-root");
            assert!(
                (rect.size.width - MAX_W).abs() <= EPS,
                "C::StructuralContainer max_width — a root Stack declaring \
                 .max_width({MAX_W}) must CAP the {vw}-px viewport-fill to {MAX_W}. A \
                 measured {vw} means the ls.max_width compose was dropped (the arm \
                 ignored node_sizing's max). rect = {rect:?}",
                vw = VIEW.width,
            );
            assert!(
                (rect.size.height - MAX_H).abs() <= EPS,
                "C::StructuralContainer max_height — .max_height({MAX_H}) must CAP \
                 the {vh}-px viewport-fill to {MAX_H}. rect = {rect:?}",
                vh = VIEW.height,
            );
            assert!(
                rect.size.width + EPS < VIEW.width && rect.size.height + EPS < VIEW.height,
                "C::StructuralContainer max (non-vacuous) — both axes strictly below \
                 the viewport ({vw}×{vh}). rect = {rect:?}",
                vw = VIEW.width,
                vh = VIEW.height,
            );
        });
    });
}

/// A NON-root `Stack` (own_size: None) in a `Row` declaring `.min_width(300)`
/// must solve its OWN width to ≈300: the own-size-only structural node's
/// natural main-axis extent (its child placement is post-solve, so the node's
/// in-flow width is ~0) is FLOORED by the overlay `min_size.width` (300) the
/// arm composes (shadow.rs ~1694-1695, `compose_min_floor`).
///
/// Band-aid-immunity: pins width≈300, strictly above 0. Dropping the
/// `ls.min_width` compose collapses the structural node's width to ~0.
#[test]
fn structural_container_min_width_floors_in_row() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const MIN_W: f32 = 300.0;

            let mut rt = make_runtime(0x66_cc_05);
            let inner = rt.scope_run(|| {
                stack()
                    .child(MeasureBox { w: 40.0, h: 30.0 })
                    .min_width(Dimension::Px(MIN_W))
            });
            let view = rt.scope_run(|| row().align(AlignItems::Start).child(inner));

            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            let stack_id = single_node_of_type(&rt, root, "Stack");
            let rect = bounds_of(&rt, stack_id, "sc-min-width-stack");
            assert!(
                (rect.size.width - MIN_W).abs() <= EPS,
                "C::StructuralContainer min_width — a non-root Stack declaring \
                 .min_width({MIN_W}) in a Row must FLOOR its own-size-only node to \
                 {MIN_W}. A measured ~0 means the ls.min_width compose was dropped. \
                 rect = {rect:?}",
            );
            assert!(
                rect.size.width > EPS,
                "C::StructuralContainer min_width (non-vacuous) — the floored width \
                 ({w}) must be strictly above 0. rect = {rect:?}",
                w = rect.size.width,
            );
        });
    });
}

/// A NON-root `Stack` (own_size: None) in a `Column` declaring
/// `.min_height(280)` must solve its OWN height to ≈280: the structural node's
/// in-flow block extent (~0) is FLOORED by the overlay `min_size.height` (280)
/// the arm composes (shadow.rs ~1697-1698, `compose_min_floor`). The block-axis
/// twin of the `min_width` case (the `Column`-main-axis floor).
///
/// Band-aid-immunity: pins height≈280, strictly above 0. Dropping the
/// `ls.min_height` compose collapses the structural node's height to ~0.
#[test]
fn structural_container_min_height_floors_in_column() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const MIN_H: f32 = 280.0;

            let mut rt = make_runtime(0x66_cc_06);
            let inner = rt.scope_run(|| {
                stack()
                    .child(MeasureBox { w: 40.0, h: 30.0 })
                    .min_height(Dimension::Px(MIN_H))
            });
            let view = rt.scope_run(|| column().align(AlignItems::Start).child(inner));

            let (root, _h) = rt.insert_dyn_scoped(Box::new(view));
            rt.set_root(root);
            rt.layout(VIEW);

            let stack_id = single_node_of_type(&rt, root, "Stack");
            let rect = bounds_of(&rt, stack_id, "sc-min-height-stack");
            assert!(
                (rect.size.height - MIN_H).abs() <= EPS,
                "C::StructuralContainer min_height — a non-root Stack declaring \
                 .min_height({MIN_H}) in a Column must FLOOR its own-size-only node \
                 to {MIN_H}. A measured ~0 means the ls.min_height compose was \
                 dropped. rect = {rect:?}",
            );
            assert!(
                rect.size.height > EPS,
                "C::StructuralContainer min_height (non-vacuous) — the floored \
                 height ({h}) must be strictly above 0. rect = {rect:?}",
                h = rect.size.height,
            );
        });
    });
}

// ─────────────────────────────────────────────────────────────────────────
// (C) None-arm full-bleed Percent(1.0) child size (shadow.rs ~837-840).
// ─────────────────────────────────────────────────────────────────────────

/// A `SelectableRow` (`FillContainer { full_bleed_child: true }`) sized
/// 220×90, wrapping a NO-HOOK `BareBox` leaf (30×20, no measure context, no
/// contribution): the full-bleed child must FILL the row at ≈220×90, NOT its
/// own 30×20 intrinsic. The reconcile loop's `None`-arm full-bleed branch
/// stamps the child `Percent(1.0) × Percent(1.0)` (shadow.rs ~837-840), so the
/// connected solve sizes it to the full row box.
///
/// Band-aid-immunity: pins the child to the row box (220×90), strictly larger
/// than its 30×20 intrinsic on BOTH axes. Dropping the `parent_full_bleed`
/// `Percent(1.0)` size override leaves the no-hook leaf at its measured
/// intrinsic (the no-hook-leaf `min_size` floor → ~30×20), so the child no
/// longer fills the row.
#[test]
fn full_bleed_no_hook_child_fills_the_row() {
    on_main(|| {
        let scope = SignalScope::new();
        scope.run(|| {
            const ROW_W: f32 = 220.0;
            const ROW_H: f32 = 90.0;
            const CHILD_INTRINSIC_W: f32 = 30.0;
            const CHILD_INTRINSIC_H: f32 = 20.0;

            let mut rt = make_runtime(0x66_cc_07);
            let rowsel = rt.scope_run(|| {
                selectable_row(BareBox {
                    w: CHILD_INTRINSIC_W,
                    h: CHILD_INTRINSIC_H,
                })
                .width(Dimension::Px(ROW_W))
                .height(Dimension::Px(ROW_H))
            });

            let (root, _h) = rt.insert_dyn_scoped(Box::new(rowsel));
            rt.set_root(root);
            rt.layout(VIEW);

            // Precondition: the row itself is sized 220×90.
            let rowrect = bounds_of(&rt, root, "fb-selectable-row");
            assert!(
                (rowrect.size.width - ROW_W).abs() <= EPS
                    && (rowrect.size.height - ROW_H).abs() <= EPS,
                "full-bleed precondition — the SelectableRow must be sized \
                 {ROW_W}×{ROW_H}. rect = {rowrect:?}",
            );

            let child_id = single_node_of_type(&rt, root, "BareBox");
            let rect = bounds_of(&rt, child_id, "fb-bare-child");
            assert!(
                (rect.size.width - ROW_W).abs() <= EPS,
                "None-arm full-bleed Percent — the no-hook content leaf must FILL \
                 the row WIDTH ({ROW_W}) via the Percent(1.0) size override, NOT its \
                 {CHILD_INTRINSIC_W}-px intrinsic. A measured ~{CHILD_INTRINSIC_W} \
                 means the parent_full_bleed Percent(1.0) size stamp was dropped. \
                 rect = {rect:?}",
            );
            assert!(
                (rect.size.height - ROW_H).abs() <= EPS,
                "None-arm full-bleed Percent — the no-hook content leaf must FILL \
                 the row HEIGHT ({ROW_H}) via Percent(1.0), NOT its \
                 {CHILD_INTRINSIC_H}-px intrinsic. rect = {rect:?}",
            );
            assert!(
                rect.size.width > CHILD_INTRINSIC_W + EPS
                    && rect.size.height > CHILD_INTRINSIC_H + EPS,
                "None-arm full-bleed Percent (non-vacuous) — the filled child \
                 ({w}×{h}) must be strictly larger than its \
                 {CHILD_INTRINSIC_W}×{CHILD_INTRINSIC_H} intrinsic on both axes. \
                 rect = {rect:?}",
                w = rect.size.width,
                h = rect.size.height,
            );
        });
    });
}
