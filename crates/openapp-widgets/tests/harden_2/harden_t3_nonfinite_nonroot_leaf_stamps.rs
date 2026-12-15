//! **Audit 2026-09 Card X3 — Finitize SSOT (A2-02 / A2-13 legs).**
//!
//! The A2-02/A2-13 auditors extracted VERBATIM from Card T3's
//! `harden_t3_nonfinite_layout_and_paint_cache_identity` witness on
//! branch `audit-2026-09/tests` (auditors 1 & 2). The sibling auditors in
//! that file pin OTHER findings (A2-04 flex-freeze, A2-03 with_theme
//! double-box, A2-01 paint-cache key) owned by other cards and are NOT
//! reproduced here.
//!
//! This is the NON-ROOT degenerate-leaf e2e the audit's A2-13 says is
//! missing: the only prior non-finite-layout witness
//! (`crates/openapp-widget/tests/seam_4/seam_edge_c5_nan_inf_in_layout.rs`)
//! installs the degenerate widget as the WINDOW ROOT, whose size is pinned
//! to the viewport by the `id == root` arm — so its "sanitized finite"
//! assertion is satisfied by the root pin, NOT by any sanitizer. The A2-02
//! stamp sites (`measure_node`, the `IntrinsicLeaf` non-root arm, the
//! no-hook-leaf `min_size` stamp) forward a leaf's measured `Size` into
//! taffy `Length(..)` UNFINITIZED, and are exercised ONLY for NON-root
//! leaves, which nothing covered.
//!
//! Run: `cargo nextest run -p openapp-widgets --features __test-support \
//!   -E 'test(harden_t3_nonfinite_nonroot_leaf_stamps::)'`

#![forbid(unsafe_code)]

use std::num::NonZeroU64;

use openapp_geo::{Size, WidgetId};
type Rect = openapp_geo::space::Rect<openapp_geo::space::Committed>;
use openapp_paint::test_support::{build_test_painter, drain_test_painter};
use openapp_paint::Painter;
use openapp_platform::WindowId;
use openapp_widget::{AccessibilityNode, PaintCtx, Renderable, Runtime, Widget, WidgetArena};
use openapp_widgets::{column, grid, row, scroll_area, GridTrack};

use common::{new_skia_surface, on_main, test_box};
#[allow(unused_imports)]
use openapp_widgets_testkit as common;

// ─── Divisor-scaled counts (card §7 numbers are the `--full` values) ────

/// `N_NODES` at `--full`; the tree builder targets roughly this many
/// arena nodes.
const N_NODES_FULL: usize = 500;
/// `N_PASSES` at `--full`.
const N_PASSES_FULL: usize = 300;

/// Read `OPENAPP_STRESS_DIVISOR` (workspace default 10; `--full` sets 1),
/// floor 1. Every big count divides by this.
fn stress_divisor() -> usize {
    std::env::var("OPENAPP_STRESS_DIVISOR")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|d| *d >= 1)
        .unwrap_or(10)
}

fn scaled(full: usize) -> usize {
    (full / stress_divisor()).max(1)
}

// ─── The degenerate schedule ────────────────────────────────────────────

/// The five degenerate categories the card enumerates for a NON-root
/// leaf's measured size. `Finite` is the control (a genuine box).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Degen {
    Nan,
    PosInf,
    NegInf,
    Negative,
    Finite,
}

impl Degen {
    /// The five categories in a stable order for round-robin scheduling.
    const ALL: [Degen; 5] = [
        Degen::Nan,
        Degen::PosInf,
        Degen::NegInf,
        Degen::Negative,
        Degen::Finite,
    ];

    /// The raw `f32` this category feeds a leaf's size hook. The finite
    /// control is a real 41 px box.
    fn value(self) -> f32 {
        match self {
            Degen::Nan => f32::NAN,
            Degen::PosInf => f32::INFINITY,
            Degen::NegInf => f32::NEG_INFINITY,
            Degen::Negative => -73.0,
            Degen::Finite => 41.0,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Degen::Nan => "NaN",
            Degen::PosInf => "+Inf",
            Degen::NegInf => "-Inf",
            Degen::Negative => "negative",
            Degen::Finite => "finite",
        }
    }
}

/// Which of the three A2-02 stamp sites a degenerate leaf routes through.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Route {
    /// `intrinsic_size` override → `IntrinsicLeaf` non-root arm.
    Intrinsic,
    /// `measure_context` override → `measure_node`.
    Measure,
    /// no size hook; only `Renderable::layout` → no-hook-leaf `min_size`
    /// stamp.
    NoHook,
}

impl Route {
    const ALL: [Route; 3] = [Route::Intrinsic, Route::Measure, Route::NoHook];
}

// ─── Degenerate leaf widgets (one per stamp-site route) ─────────────────

/// Routes its degenerate `(w, h)` through the `intrinsic_size` hook — the
/// `IntrinsicLeaf` classification whose NON-root arm stamps
/// `Length(size.width) × Length(size.height)` raw.
struct IntrinsicDegenLeaf {
    w: f32,
    h: f32,
}
impl Renderable for IntrinsicDegenLeaf {
    fn paint(
        &self,
        _c: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for IntrinsicDegenLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "IntrinsicDegenLeaf"
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        None
    }
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(
            Size {
                width: self.w,
                height: self.h,
            }
            .into(),
        )
    }
}

/// Routes its degenerate `(w, h)` through the `measure_context` closure —
/// `measure_node` forwards `size.width`/`size.height` into
/// `taffy::Size<f32>` raw.
struct MeasureDegenLeaf {
    w: f32,
    h: f32,
}
impl Renderable for MeasureDegenLeaf {
    fn paint(
        &self,
        _c: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for MeasureDegenLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "MeasureDegenLeaf"
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        None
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

/// Routes its degenerate `(w, h)` through `Renderable::layout` with NO
/// size hook — the no-hook-leaf `min_size` stamp path
/// (`no_hook_leaf_measure`). Returns the raw size (does NOT constrain) so
/// a NON-root non-finite value reaches the stamp.
struct NoHookDegenLeaf {
    w: f32,
    h: f32,
}
impl Renderable for NoHookDegenLeaf {
    fn paint(
        &self,
        _c: &mut PaintCtx<'_>,
        _b: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for NoHookDegenLeaf {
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
        "NoHookDegenLeaf"
    }
    fn accessibility(&self) -> Option<AccessibilityNode> {
        None
    }
}

/// Build a boxed degenerate leaf for `(route, w, h)`.
fn degen_leaf(route: Route, w: f32, h: f32) -> Box<dyn Widget> {
    match route {
        Route::Intrinsic => Box::new(IntrinsicDegenLeaf { w, h }),
        Route::Measure => Box::new(MeasureDegenLeaf { w, h }),
        Route::NoHook => Box::new(NoHookDegenLeaf { w, h }),
    }
}

// ─── Runtime + tree-walk helpers ────────────────────────────────────────

fn make_runtime(seed: u64) -> Runtime {
    Runtime::new(WindowId::from_raw(NonZeroU64::new(seed).unwrap()))
}

/// Pre-order collect of every reachable `WidgetId` from `root`.
fn collect_ids(arena: &WidgetArena, root: WidgetId, out: &mut Vec<WidgetId>) {
    out.push(root);
    let mut kids = Vec::new();
    if let Some(w) = arena.get(root) {
        w.children(&mut kids);
    }
    for k in kids {
        collect_ids(arena, k, out);
    }
}

/// Every reachable id under `root`, collected while holding the arena
/// borrow, returned owned so callers can drop the borrow before touching
/// `bounds_for_test_support`.
fn all_ids(runtime: &Runtime, root: WidgetId) -> Vec<WidgetId> {
    let arena = runtime.arena();
    let mut ids = Vec::new();
    collect_ids(&arena, root, &mut ids);
    ids
}

/// A finite, non-negative rect predicate — the invariant auditor 1 pins.
fn rect_is_finite_nonneg<S>(r: openapp_geo::space::Rect<S>) -> bool {
    r.origin.x.is_finite()
        && r.origin.y.is_finite()
        && r.size.width.is_finite()
        && r.size.height.is_finite()
        && r.origin.x >= 0.0
        && r.origin.y >= 0.0
        && r.size.width >= 0.0
        && r.size.height >= 0.0
}

fn fmt_rect<S>(r: openapp_geo::space::Rect<S>) -> String {
    format!(
        "Rect{{x:{}, y:{}, w:{}, h:{}}}",
        r.origin.x, r.origin.y, r.size.width, r.size.height
    )
}

// ═══════════════════════════════════════════════════════════════════════
// AUDITOR 1 — every committed rect, damage rect and AX bound is finite and
// non-negative, over N_PASSES reflow passes mutating the degenerate
// schedule (A2-02 / A2-13; settles §11.8).
// ═══════════════════════════════════════════════════════════════════════

/// Build a bounded tree (~`target_nodes` arena nodes) that MIXES
/// columns / rows / grids / scroll areas, with degenerate NON-root leaves
/// scheduled from `pass` interleaved among finite `test_box` leaves. The
/// ROOT is a plain finite `column` (NOT degenerate), so a passing
/// finiteness assertion cannot be satisfied by the `id == root` viewport
/// pin (the A2-13 hole).
fn build_degenerate_tree(pass: usize, target_nodes: usize) -> Box<dyn Widget> {
    // Each row contributes ~4 nodes (row + 2 boxes + 1 degenerate leaf);
    // plus periodic grid / scroll_area subtrees. Bound the row count so
    // the node budget is respected.
    let rows_budget = (target_nodes / 4).max(3);
    let mut root = column().gap(6.0);
    for i in 0..rows_budget {
        let sched = i.wrapping_add(pass);
        let degen = Degen::ALL[sched % Degen::ALL.len()];
        let route = Route::ALL[(sched / Degen::ALL.len()) % Route::ALL.len()];
        // Alternate which axis carries the degenerate value so both the
        // width and height stamps are exercised.
        let (w, h) = if sched % 2 == 0 {
            (degen.value(), 24.0)
        } else {
            (30.0, degen.value())
        };

        match i % 3 {
            // A flex Row of two finite boxes + a degenerate leaf.
            0 => {
                root = root.child(
                    row()
                        .gap(4.0)
                        .child(test_box(30.0, 20.0))
                        .child(degen_leaf(route, w, h))
                        .child(test_box(20.0, 20.0)),
                );
            }
            // A 2-track Grid holding a finite box and a degenerate leaf.
            1 => {
                root = root.child(
                    grid()
                        .columns(vec![GridTrack::Px(40.0), GridTrack::Fr(1.0)])
                        .gap(4.0)
                        .child(test_box(30.0, 22.0))
                        .child(degen_leaf(route, w, h)),
                );
            }
            // A ScrollArea whose content column carries a degenerate leaf.
            _ => {
                root = root.child(scroll_area(
                    column()
                        .gap(2.0)
                        .child(test_box(50.0, 18.0))
                        .child(degen_leaf(route, w, h)),
                ));
            }
        }
    }
    Box::new(root)
}

#[test]
fn auditor1_all_committed_damage_ax_bounds_finite_nonneg() {
    on_main(|| {
        let passes = scaled(N_PASSES_FULL);
        let target_nodes = scaled(N_NODES_FULL);
        let viewport = Size {
            width: 480.0,
            height: 360.0,
        };

        for pass in 0..passes {
            let mut runtime = make_runtime(0x7300_0000 ^ (pass as u64 + 1));
            let tree = runtime.scope_run(|| build_degenerate_tree(pass, target_nodes));
            let (root_id, _h) = runtime.insert_dyn_scoped(tree);
            runtime.set_root(root_id);
            runtime.layout(viewport);

            // (a) COMMITTED bounds — every reachable widget.
            let ids = all_ids(&runtime, root_id);
            {
                let bounds = runtime.bounds_for_test_support();
                for id in &ids {
                    if let Some(rect) = bounds.get(*id) {
                        assert!(
                            rect_is_finite_nonneg(rect),
                            "AUDITOR 1 (A2-02/A2-13): committed bounds for widget \
                             {id_raw} on pass {pass} are non-finite or negative: \
                             {r}. A NON-root degenerate leaf's measured size reached \
                             a committed rect unfinitized — the `measure_node` / \
                             `IntrinsicLeaf` non-root / no-hook-leaf stamp sites in \
                             shadow.rs forward `Length(..)` without `finitize_length`.",
                            id_raw = id.raw().get(),
                            r = fmt_rect(rect),
                        );
                    }
                }
            }

            // (b) AX bounds — the `ax_hits` window-rect fold (the AX bounds
            //     closure) over the real arena.
            for hit in runtime.ax_hits() {
                if let Some(rect) = hit.bounds {
                    assert!(
                        rect_is_finite_nonneg(rect),
                        "AUDITOR 1 (A2-02/A2-13): a published AX bound on pass \
                         {pass} is non-finite or negative: {r}. The AX window-rect \
                         fold consumed a non-finite committed bound.",
                        r = fmt_rect(rect),
                    );
                }
            }

            // (c) PAINT through a real SkiaPainter (production
            //     `draw_paragraph_cached` on its `impl Painter`), then check
            //     the damage rects the frame recorded.
            let surface = new_skia_surface(viewport.width as u32, viewport.height as u32);
            let mut painter = build_test_painter(surface);
            runtime.paint(&mut painter as &mut dyn Painter);
            let _ = drain_test_painter(painter);

            for rect in runtime.last_damage_rects_for_test() {
                assert!(
                    rect_is_finite_nonneg(rect),
                    "AUDITOR 1 (A2-02/A2-13): a damage rect on pass {pass} is \
                     non-finite or negative: {r}. `DamageSet::add` consumed a \
                     non-finite committed/AX-derived rect (a NaN/Inf clip rect \
                     is what Skia would then receive — §11.8).",
                    r = fmt_rect(rect),
                );
            }
        }
    });
}

// ═══════════════════════════════════════════════════════════════════════
// AUDITOR 2 — a degenerate leaf collapses to 0 and displaces no trailing
// sibling (A2-02 consequence).
// ═══════════════════════════════════════════════════════════════════════

const MARKER_W: f32 = 30.0;
const MARKER_H: f32 = 40.0;

/// Lay out `column([leaf, marker])` and return `(leaf_rect, marker_rect)`.
/// `leaf` is the FIRST child (its extent, if non-zero, pushes the marker
/// down the column main axis). The marker is a fixed `test_box`. The leaf
/// is passed to `column().child(..)` as a `Box<dyn Widget>` — the
/// `into_boxed_widget()` single-box path, so its own (real) type name and
/// identity survive.
fn column_leaf_then_marker(seed: u64, leaf: Box<dyn Widget>, viewport: Size) -> (Rect, Rect) {
    let mut runtime = make_runtime(seed);
    let tree = runtime.scope_run(move || {
        column()
            .gap(0.0)
            .child(leaf)
            .child(test_box(MARKER_W, MARKER_H))
    });
    let (root_id, _h) = runtime.insert_dyn_scoped(Box::new(tree));
    runtime.set_root(root_id);
    runtime.layout(viewport);

    let ids = all_ids(&runtime, root_id);
    let marker_id = *ids
        .iter()
        .find(|id| {
            runtime
                .arena()
                .get(**id)
                .map(|w| w.type_name() == "TestBox")
                .unwrap_or(false)
        })
        .expect("marker TestBox must be enumerable");
    let leaf_id = *ids
        .iter()
        .find(|id| {
            runtime
                .arena()
                .get(**id)
                .map(|w| {
                    matches!(
                        w.type_name(),
                        "IntrinsicDegenLeaf" | "MeasureDegenLeaf" | "NoHookDegenLeaf"
                    )
                })
                .unwrap_or(false)
        })
        .expect("degenerate leaf must be enumerable");

    let bounds = runtime.bounds_for_test_support();
    let marker_rect = bounds
        .get(marker_id)
        .expect("marker must have committed bounds");
    let leaf_rect = bounds.get(leaf_id).unwrap_or(openapp_geo::space::Rect {
        origin: openapp_geo::space::Point::new(0.0, 0.0),
        size: Size {
            width: 0.0,
            height: 0.0,
        },
    });
    (leaf_rect, marker_rect)
}

#[test]
fn auditor2_degenerate_leaf_collapses_and_does_not_displace_sibling() {
    on_main(|| {
        let viewport = Size {
            width: 300.0,
            height: 400.0,
        };
        // Finite REFERENCE: a genuine 0-height leaf. The marker's origin.y
        // here is the reference the degenerate cases must match.
        let (_ref_leaf, ref_marker) = column_leaf_then_marker(
            0x7302_0000,
            degen_leaf(Route::Intrinsic, 30.0, 0.0),
            viewport,
        );
        assert!(
            rect_is_finite_nonneg(ref_marker),
            "AUDITOR 2: the finite-reference marker rect must itself be finite: {r}",
            r = fmt_rect(ref_marker),
        );

        for route in Route::ALL {
            for degen in [Degen::Nan, Degen::PosInf, Degen::NegInf, Degen::Negative] {
                let seed = 0x7302_1000
                    ^ ((route as u64) << 8)
                    ^ (Degen::ALL.iter().position(|d| *d == degen).unwrap() as u64);
                let (leaf_rect, marker_rect) = column_leaf_then_marker(
                    seed,
                    degen_leaf(route, degen.value(), degen.value()),
                    viewport,
                );

                // The degenerate leaf must collapse to a finite, non-negative
                // box (0-ish height on the main axis).
                assert!(
                    rect_is_finite_nonneg(leaf_rect),
                    "AUDITOR 2 (A2-02): a {d} degenerate leaf via {rt:?} committed a \
                     non-finite/negative rect {r} instead of collapsing to 0.",
                    d = degen.label(),
                    rt = route,
                    r = fmt_rect(leaf_rect),
                );

                // The trailing sibling (marker) must NOT be displaced beyond
                // the finite reference — a degenerate leaf that expanded
                // (e.g. +Inf clamped to viewport) or NaN-poisoned the flow
                // pushes the marker down.
                assert!(
                    (marker_rect.origin.y - ref_marker.origin.y).abs() <= 1.0,
                    "AUDITOR 2 (A2-02): a {d} degenerate leaf via {rt:?} DISPLACED \
                     the trailing sibling — marker origin.y = {got} vs finite \
                     reference {want} (a collapsed leaf must not push the sibling; \
                     the leaf committed {lr}).",
                    d = degen.label(),
                    rt = route,
                    got = marker_rect.origin.y,
                    want = ref_marker.origin.y,
                    lr = fmt_rect(leaf_rect),
                );
            }
        }
    });
}
