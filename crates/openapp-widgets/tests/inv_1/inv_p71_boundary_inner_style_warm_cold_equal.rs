//! Phase 7.1 **T4-b F1-G fix** — the split boundary's DETACHED inner root must
//! present the SAME container context to its children as the CONNECTED boundary
//! node does. A `layout_boundary()` whose interior is solved as its own taffy
//! root (mechanism (b)) must lay out its children under the boundary's OWN
//! `flex_direction` / `gap` / `padding` / `align_items` / `justify_content` (and
//! a `GridContainer` boundary's entire grid template) — NOT the taffy defaults
//! (flex `Row`, gap `0`, padding `0`, `align_items` Stretch) the inner root was
//! minted with and, pre-F1-G, never re-styled.
//!
//! ╔═══════════════════════════════════════════════════════════════════════╗
//! ║ MANDATORY F1-G WITNESS SET. Authored GREEN (is_red = false): each leg   ║
//! ║ PASSES after the F1-G fix (`solve()`'s `(4c)` arm styles the inner root ║
//! ║ from the boundary's OWN resolved outer style via                        ║
//! ║ `boundary_inner_root_style`, copying the container context + neutral-    ║
//! ║ izing the outer-facing fields + setting `size` to the solved box). Each  ║
//! ║ goes RED under AP#18 revert-replay (revert the inner-root styling → the  ║
//! ║ inner root stays `taffy::Style::default()` → the padded / gapped /       ║
//! ║ justify-End / grid interior is placed under flex `Row` / gap `0` /       ║
//! ║ padding `0`, diverging from the connected cold oracle).                  ║
//! ║ DO NOT delete / `#[ignore]` / weaken `to_bits` equality / swap the      ║
//! ║ fresh-runtime COLD oracle for a same-runtime re-pass (`x == x` under a   ║
//! ║ nothing-dirty skip gate). DO NOT collapse the multi-child /             ║
//! ║ padding / gap / justify-End / grid shapes to a single-child gap-0        ║
//! ║ box (the exact shape where the DEFAULT inner root coincides with truth   ║
//! ║ — the blind spot F1-G closes).                                           ║
//! ║ Registry: docs/build/phase7.1/INDEX.md.                                ║
//! ╚═══════════════════════════════════════════════════════════════════════╝
//!
//! # Why the pre-F1-G split scrambled children (council block F1-G)
//!
//! The inner root is minted `taffy::TaffyTree::new_leaf(taffy::Style::default())`
//! in `ShadowTree::reconcile` and, before F1-G, was NEVER re-styled. So the
//! detached interior solve (`ShadowTree::solve`'s `(4c)` arm) ran under taffy's
//! default container style — flex `Row`, `gap 0`, `padding 0`, `align_items`
//! Stretch — regardless of what the boundary declared. A definite flex-COLUMN
//! boundary with `gap 8` + `padding 10` holding two leaves committed its interior
//! as a padding-less ROW at the origin, versus the connected truth (a padded,
//! gapped Column). Every landed split warm/cold witness happened to use exactly
//! ONE interior child with `gap 0` / `padding 0` — the ONLY shape where the
//! default inner root coincides with the truth — so the blind spot survived.
//!
//! # The property (band-aid-immune, vacuity-immune)
//!
//! Build a tree containing a definite `layout_boundary()` whose container
//! context is NON-default (a Column with gap+padding; a justify-End / SpaceBetween
//! Row; a Grid with a real template). Bootstrap-settle it (records the boundary's
//! solved size; the split is NOT yet engaged — the one-pass-lagged bootstrap
//! engages on the first REAL interior edit, since a pure settle frame is elided by
//! the P4.15.15 nothing-dirty skip gate), then drive a SIZE-CHANGING interior edit
//! that ENGAGES the split and re-solves the interior through the F1-G-styled inner
//! root, and settle to steady state. The WARM committed `WidgetBounds` — for the
//! boundary, EVERY interior child, and the exterior sibling — must be
//! `f32::to_bits`-equal to a FRESH COLD runtime's single from-scratch solve at the
//! edited value (which lays the interior out CONNECTEDLY under the boundary's real
//! style). The size-changing edit is LOAD-BEARING: it is what engages the split,
//! so the compared warm state is the genuinely-SPLIT interior F1-G governs — not a
//! vacuous connected-bootstrap pass (which is trivially cold-equal and does NOT
//! gate the fix).
//!
//! The COLD side genuinely computes by construction (a fresh runtime caches
//! nothing), so no nothing-dirty skip gate can vacuate the comparison.
//!
//! # AP#18 revert-replay
//!
//! Reverting `boundary_inner_root_style` (leaving the inner root
//! `taffy::Style::default()`) re-REDs every leg here at the interior-child /
//! boundary bit-compare: the Column-with-padding interior collapses to a
//! padding-less Row, the justify-End children pack to the start, the grid cells
//! ignore the template. The unflagged CONTROL leg stays GREEN under the revert
//! (no split, no inner root) — the attribution proof that the split is the sole
//! cause.
//!
//! # Seam (canonical)
//!
//! Rects via `Runtime::bounds_for_test_support().get(id)`; ids from the recursive
//! `Widget::children` walk from `Runtime::root()`. Fresh-arena id allocation is
//! deterministic, so warm and cold enumerate the identical id set. Runs on the
//! singleton main worker (`on_main`): `Runtime` + the openapp-signals runtime are
//! thread-affine.

#![forbid(unsafe_code)]

#[allow(unused_imports)]
use crate::inv_p413_common;
use inv_p413_common::on_main;

use std::num::NonZeroU64;

use openapp_geo::{Insets, Size, WidgetId};
use openapp_platform::WindowId;
use openapp_signals::{Signal, SignalScope};
use openapp_widget::{
    AlignItems, FlexDirection, GridChildPlacement, GridTrackContribution, JustifyContent,
    LayoutStyle, PaintCtx, Renderable, Runtime, TaffyStyleContribution, Widget, WidgetArena,
};

// ── Shared helpers ────────────────────────────────────────────────────

fn rect_bits_equal(a: [f32; 4], b: [f32; 4]) -> bool {
    a[0].to_bits() == b[0].to_bits()
        && a[1].to_bits() == b[1].to_bits()
        && a[2].to_bits() == b[2].to_bits()
        && a[3].to_bits() == b[3].to_bits()
}

fn approx(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

const VIEWPORT: Size = Size {
    width: 640.0,
    height: 480.0,
};

const SIBLING_W: f32 = 50.0;
const SIBLING_H: f32 = 30.0;

type Geometry = Vec<(String, Option<[f32; 4]>)>;

fn geometry(runtime: &Runtime, root: WidgetId) -> Geometry {
    let bounds = runtime.bounds_for_test_support();
    let arena = runtime.arena();
    let mut out: Geometry = Vec::new();
    let mut stack: Vec<WidgetId> = vec![root];
    while let Some(id) = stack.pop() {
        let Some(w) = arena.get(id) else { continue };
        let rect = bounds
            .get(id)
            .map(|r| [r.origin.x, r.origin.y, r.size.width, r.size.height]);
        out.push((w.type_name().to_string(), rect));
        let mut kids: Vec<WidgetId> = Vec::new();
        w.children(&mut kids);
        for k in kids.into_iter().rev() {
            stack.push(k);
        }
    }
    out
}

fn assert_geometry_bit_equal(warm: &Geometry, cold: &Geometry, label: &str) {
    assert_eq!(
        warm.len(),
        cold.len(),
        "[{label}] EQUALITY VIOLATION: warm walked {} widgets, cold {} — identical trees must \
         enumerate identical structures.",
        warm.len(),
        cold.len()
    );
    for (i, ((wn, wr), (cn, cr))) in warm.iter().zip(cold.iter()).enumerate() {
        assert_eq!(
            wn, cn,
            "[{label}] EQUALITY VIOLATION: DFS position {i} is `{wn}` warm but `{cn}` cold."
        );
        let wr = wr.unwrap_or_else(|| {
            panic!(
                "[{label}] EQUALITY VIOLATION: `{wn}` (pos {i}) has NO rect after the WARM split."
            )
        });
        let cr = cr.unwrap_or_else(|| {
            panic!("[{label}] HARNESS PREMISE: cold `{cn}` (pos {i}) has no rect.")
        });
        assert!(
            wr.iter().all(|x| x.is_finite()) && cr.iter().all(|x| x.is_finite()),
            "[{label}] EQUALITY VIOLATION: non-finite rect at `{wn}`: {wr:?} vs {cr:?}."
        );
        assert!(
            rect_bits_equal(wr, cr),
            "[{label}] EQUALITY VIOLATION [F1-G]: `{wn}` (pos {i}) differs BIT-PATTERN between the \
             WARM split (boundary solved as its own detached taffy root) and the COLD connected \
             oracle.\n  warm = {wr:?}\n  cold = {cr:?}\nThe split's inner root did NOT carry the \
             boundary's container context: `flex_direction` / `gap` / `padding` / `align_items` / \
             `justify_content` (or a grid template) was replaced by taffy defaults (flex Row, gap \
             0, padding 0). The F1-G fix styles the inner root from the boundary's OWN resolved \
             outer style (`boundary_inner_root_style`). Do NOT weaken the compare; do NOT replace \
             the cold oracle with a same-runtime re-pass."
        );
    }
    assert!(
        warm.len() >= 4,
        "[{label}] NON-VACUITY: only {} widgets compared (need >= 4).",
        warm.len()
    );
}

// ── Fixtures ──────────────────────────────────────────────────────────

/// A fixed-size intrinsic leaf (an interior child OR the exterior sibling).
struct FixedLeaf {
    name: &'static str,
    w: f32,
    h: f32,
}
impl Renderable for FixedLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FixedLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        self.name
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: self.w,
            height: self.h,
        }))
    }
}

/// An interior content leaf whose square side tracks a `LayoutAffecting`
/// signal — the SECONDARY interior-edit leg drives it; on the primary
/// (settle-only) legs it never changes.
struct ContentLeaf {
    name: &'static str,
    side: Signal<f32>,
}
impl Renderable for ContentLeaf {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for ContentLeaf {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        self.name
    }
    fn children(&self, _out: &mut Vec<WidgetId>) {}
    fn intrinsic_size(
        &self,
        _: &openapp_widget::MeasureCtx<'_>,
    ) -> Option<openapp_widget::IntrinsicSize> {
        let s = self.side.get();
        Some(openapp_widget::IntrinsicSize::rigid(Size {
            width: s,
            height: s,
        }))
    }
}

/// A FLEX boundary: a definite `Px × Px` box (split-eligible under F1) with a
/// caller-chosen axis / gap / padding / align / justify. `flag` toggles the
/// `layout_boundary()` opt-in so the SAME fixture is the flagged boundary AND
/// the unflagged CONTROL.
struct FlexBoundary {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
    w: f32,
    h: f32,
    axis: FlexDirection,
    gap: f32,
    padding: Insets,
    align: AlignItems,
    justify: JustifyContent,
    flag: bool,
}
impl Renderable for FlexBoundary {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for FlexBoundary {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "FlexBoundary"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        for child in std::mem::take(&mut self.inline) {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(
            TaffyStyleContribution::flex(self.axis)
                .with_gap(self.gap)
                .with_padding(self.padding)
                .with_align(self.align)
                .with_justify(self.justify),
        )
    }
    fn layout_style(&self) -> LayoutStyle {
        LayoutStyle::default()
            .with_width(openapp_widget::Dimension::Px(self.w))
            .with_height(openapp_widget::Dimension::Px(self.h))
    }
    fn layout_boundary(&self) -> bool {
        self.flag
    }
}

/// A GRID boundary: a definite `Px × Px` box with a real 2-column / 2-row
/// template + gaps, placing each child into a declared cell.
struct GridBoundary {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
    w: f32,
    h: f32,
    columns: Vec<GridTrackContribution>,
    rows: Vec<GridTrackContribution>,
    column_gap: f32,
    row_gap: f32,
    /// Cell (column, row) per child, in declaration order.
    cells: Vec<(usize, usize)>,
    flag: bool,
}
impl Renderable for GridBoundary {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for GridBoundary {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "GridBoundary"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        for child in std::mem::take(&mut self.inline) {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        let placements = self
            .ids
            .iter()
            .zip(self.cells.iter())
            .map(|(id, (col, row))| GridChildPlacement::new(*id, *col, *row))
            .collect();
        Some(
            TaffyStyleContribution::grid(self.columns.clone(), self.rows.clone())
                .with_gaps(self.column_gap, self.row_gap)
                .with_placements(placements),
        )
    }
    fn layout_style(&self) -> LayoutStyle {
        LayoutStyle::default()
            .with_width(openapp_widget::Dimension::Px(self.w))
            .with_height(openapp_widget::Dimension::Px(self.h))
    }
    fn layout_boundary(&self) -> bool {
        self.flag
    }
}

/// The window root: a Column filling the viewport, holding [boundary, sibling].
struct RootColumn {
    inline: Vec<Box<dyn Widget>>,
    ids: Vec<WidgetId>,
}
impl Renderable for RootColumn {
    fn paint(
        &self,
        _ctx: &mut PaintCtx<'_>,
        _bounds: openapp_geo::space::Rect<openapp_geo::space::Committed>,
    ) {
    }
}
impl Widget for RootColumn {
    fn style_properties(&self) -> Option<&openapp_widget::StyleProps> {
        None
    }

    fn type_name(&self) -> &'static str {
        "RootColumn"
    }
    fn children(&self, out: &mut Vec<WidgetId>) {
        out.extend(self.ids.iter().copied());
    }
    fn register_children(&mut self, arena: &mut WidgetArena) {
        for child in std::mem::take(&mut self.inline) {
            let (id, _h) = arena.insert_dyn(child);
            self.ids.push(id);
        }
    }
    fn taffy_style_contribution(&self) -> Option<TaffyStyleContribution> {
        Some(TaffyStyleContribution::flex(FlexDirection::Column).with_align(AlignItems::Start))
    }
}

fn root_of(boundary: Box<dyn Widget>) -> Box<dyn Widget> {
    Box::new(RootColumn {
        inline: vec![
            boundary,
            Box::new(FixedLeaf {
                name: "Sibling",
                w: SIBLING_W,
                h: SIBLING_H,
            }),
        ],
        ids: Vec::new(),
    })
}

/// Run the WARM protocol and RETURN the split-engaged final geometry:
///
///   build `tree_fn(side)` at `initial` → settle (records the boundary's solved
///   size; the split is NOT yet engaged — the one-pass-lagged bootstrap engages
///   the split on the first REAL interior edit, not on a pure settle frame the
///   P4.15.15 nothing-dirty skip gate elides) → drive a SIZE-CHANGING interior
///   edit (`side.set(edit_to)`) that ENGAGES the split AND re-solves the interior
///   through the (F1-G-styled) inner root → settle a few more passes → capture.
///
/// The size-changing edit is LOAD-BEARING: without it the split never engages and
/// the interior is solved connectedly in the window-root pass (trivially equal to
/// cold — a VACUOUS pass that does not gate F1-G). `initial != edit_to` is
/// asserted by the caller so the edit genuinely changes the interior. The
/// returned geometry is therefore the STEADY, SPLIT-ENGAGED state at `edit_to` —
/// the state F1-G governs.
fn warm_geometry(
    win: u64,
    tree_fn: &dyn Fn(Signal<f32>) -> Box<dyn Widget>,
    initial: f32,
    edit_to: f32,
) -> Geometry {
    assert!(
        !approx(initial, edit_to),
        "HARNESS: the warm edit must CHANGE the interior size (initial {initial} != {edit_to}) so \
         the split genuinely engages."
    );
    let scope = SignalScope::new();
    scope.run(|| {
        let side = Signal::new(initial);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(win).unwrap()));
        let (root_id, _h) = runtime.insert_dyn_scoped(tree_fn(side.clone()));
        runtime.set_root(root_id);

        // Bootstrap settle (records the boundary's solved size; NO split yet).
        for _ in 0..3 {
            runtime.layout(VIEWPORT);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);
        }

        // THE size-changing interior edit that ENGAGES the split.
        side.set(edit_to);
        let _ = runtime.flush_signals();
        for _ in 0..3 {
            runtime.layout(VIEWPORT);
            let mut spy = openapp_paint::test_support::MockPainter::default();
            runtime.paint(&mut spy);
        }

        geometry(&runtime, root_id)
    })
}

fn cold_geometry(
    win: u64,
    tree_fn: &dyn Fn(Signal<f32>) -> Box<dyn Widget>,
    side: f32,
) -> Geometry {
    let scope = SignalScope::new();
    scope.run(|| {
        let s = Signal::new(side);
        let mut runtime = Runtime::new(WindowId::from_raw(NonZeroU64::new(win).unwrap()));
        let (root_id, _h) = runtime.insert_dyn_scoped(tree_fn(s));
        runtime.set_root(root_id);
        runtime.layout(VIEWPORT);
        geometry(&runtime, root_id)
    })
}

/// The full check for one tree shape: the WARM SPLIT-ENGAGED geometry (built at
/// `initial`, then a size-changing interior edit to `edit_to` engages the split)
/// bit-equals a COLD from-scratch solve at `edit_to`. The size-changing edit is
/// what engages the split (the one-pass-lagged bootstrap), so this is the
/// genuinely-split state F1-G governs — NOT a vacuous connected-bootstrap pass.
fn check_shape(
    win_base: u64,
    tree_fn: &dyn Fn(Signal<f32>) -> Box<dyn Widget>,
    initial: f32,
    edit_to: f32,
    label: &str,
) {
    let warm = warm_geometry(win_base, tree_fn, initial, edit_to);
    let cold = cold_geometry(win_base + 1, tree_fn, edit_to);
    assert_geometry_bit_equal(&warm, &cold, label);
}

// ── Tree builders ─────────────────────────────────────────────────────

const BOUNDARY_W: f32 = 240.0;
const BOUNDARY_H: f32 = 220.0;

/// (a) A multi-child definite flex-COLUMN boundary with `gap 8` + `padding 10`
///     holding [ContentLeaf(side), FixedLeaf(50×20), FixedLeaf(30×15)]. The
///     council probe shape: the default inner root (Row / gap 0 / padding 0)
///     packs the three children horizontally at the origin; the truth stacks
///     them vertically at (10,10), (10, 10+side+8), … .
fn tree_flex_column_gap_pad(flag: bool) -> impl Fn(Signal<f32>) -> Box<dyn Widget> {
    move |side: Signal<f32>| {
        let boundary = FlexBoundary {
            inline: vec![
                Box::new(ContentLeaf {
                    name: "Inner0",
                    side,
                }),
                Box::new(FixedLeaf {
                    name: "Inner1",
                    w: 50.0,
                    h: 20.0,
                }),
                Box::new(FixedLeaf {
                    name: "Inner2",
                    w: 30.0,
                    h: 15.0,
                }),
            ],
            ids: Vec::new(),
            w: BOUNDARY_W,
            h: BOUNDARY_H,
            axis: FlexDirection::Column,
            gap: 8.0,
            padding: Insets {
                top: 10.0,
                right: 10.0,
                bottom: 10.0,
                left: 10.0,
            },
            align: AlignItems::Start,
            justify: JustifyContent::Start,
            flag,
        };
        root_of(Box::new(boundary))
    }
}

/// (b) A justify_content arm (extent-dependent placement): a definite flex-ROW
///     boundary with `justify: End` — the children pack to the RIGHT edge, which
///     ONLY resolves correctly if the inner root's `size` is the boundary's full
///     extent (a content-collapsed default root would pack them at the start).
fn tree_flex_row_justify(
    justify: JustifyContent,
    flag: bool,
) -> impl Fn(Signal<f32>) -> Box<dyn Widget> {
    move |side: Signal<f32>| {
        let boundary = FlexBoundary {
            inline: vec![
                Box::new(ContentLeaf {
                    name: "Inner0",
                    side,
                }),
                Box::new(FixedLeaf {
                    name: "Inner1",
                    w: 40.0,
                    h: 25.0,
                }),
            ],
            ids: Vec::new(),
            w: BOUNDARY_W,
            h: BOUNDARY_H,
            axis: FlexDirection::Row,
            gap: 6.0,
            padding: Insets {
                top: 5.0,
                right: 12.0,
                bottom: 5.0,
                left: 12.0,
            },
            align: AlignItems::Start,
            justify,
            flag,
        };
        root_of(Box::new(boundary))
    }
}

/// (c) A GridContainer definite boundary: a 2×2 template of fixed 100px columns
///     and fixed 90px rows with `column_gap 8` / `row_gap 6`, placing four
///     children into the four cells. The default (flex) inner root ignores the
///     grid template + the children's `grid_row`/`grid_column` entirely.
fn tree_grid(flag: bool) -> impl Fn(Signal<f32>) -> Box<dyn Widget> {
    move |side: Signal<f32>| {
        let boundary = GridBoundary {
            inline: vec![
                // Cell00 is signal-driven so a size-changing edit dirties the
                // interior and ENGAGES the split (the other cells are fixed).
                Box::new(ContentLeaf {
                    name: "Cell00",
                    side,
                }),
                Box::new(FixedLeaf {
                    name: "Cell10",
                    w: 40.0,
                    h: 30.0,
                }),
                Box::new(FixedLeaf {
                    name: "Cell01",
                    w: 40.0,
                    h: 30.0,
                }),
                Box::new(FixedLeaf {
                    name: "Cell11",
                    w: 40.0,
                    h: 30.0,
                }),
            ],
            ids: Vec::new(),
            w: BOUNDARY_W,
            h: BOUNDARY_H,
            columns: vec![
                GridTrackContribution::Px(100.0),
                GridTrackContribution::Px(100.0),
            ],
            rows: vec![
                GridTrackContribution::Px(90.0),
                GridTrackContribution::Px(90.0),
            ],
            column_gap: 8.0,
            row_gap: 6.0,
            cells: vec![(0, 0), (1, 0), (0, 1), (1, 1)],
            flag,
        };
        root_of(Box::new(boundary))
    }
}

// ── (a) The council probe shape ────────────────────────────────────────

/// F1-G MANDATORY (a): a multi-child definite flex-Column boundary with gap 8 +
/// padding 10 lays its interior out bit-equal to the connected cold oracle AFTER
/// the split engages AND after an interior edit.
#[test]
fn boundary_inner_style_flex_column_gap_pad_warm_cold_equal() {
    on_main(|| {
        check_shape(
            0x471C_0100,
            &tree_flex_column_gap_pad(true),
            40.0,
            95.0,
            "flex-col/gap8+pad10",
        );
    });
}

// ── (b) Extent-dependent placement (justify) ───────────────────────────

/// F1-G MANDATORY (b): a justify_content=End flex-Row boundary packs its children
/// against the RIGHT edge — resolvable ONLY when the inner root's `size` is the
/// boundary's full extent (the F1-G `size := solved box` term).
#[test]
fn boundary_inner_style_flex_row_justify_end_warm_cold_equal() {
    on_main(|| {
        check_shape(
            0x471C_0200,
            &tree_flex_row_justify(JustifyContent::End, true),
            35.0,
            70.0,
            "flex-row/justify-end",
        );
    });
}

/// F1-G MANDATORY (b, second arm): justify_content=SpaceBetween — the children
/// spread across the full extent with the gaps between them, another
/// extent-dependent placement.
#[test]
fn boundary_inner_style_flex_row_justify_space_between_warm_cold_equal() {
    on_main(|| {
        check_shape(
            0x471C_0300,
            &tree_flex_row_justify(JustifyContent::SpaceBetween, true),
            35.0,
            70.0,
            "flex-row/space-between",
        );
    });
}

// ── (c) GridContainer template + gaps preserved ────────────────────────

/// F1-G MANDATORY (c): a GridContainer definite boundary lays its cells out
/// bit-equal to the connected cold oracle — the inner root must carry
/// `display: Grid` + the grid template + gaps (the COPY-then-override captures
/// the template `Vec`s automatically).
#[test]
fn boundary_inner_style_grid_template_warm_cold_equal() {
    on_main(|| {
        check_shape(0x471C_0400, &tree_grid(true), 30.0, 55.0, "grid/2x2");
    });
}

// ── (d) Unflagged control (attribution) ────────────────────────────────

/// F1-G MANDATORY (d): the IDENTICAL flex-Column gap+padding shape with
/// `layout_boundary() == false` is warm==cold GREEN with or without the F1-G fix
/// — the split is the SOLE cause of the pre-fix scramble. Under AP#18 revert this
/// leg stays GREEN (no split, no inner root), pinning attribution.
#[test]
fn boundary_inner_style_unflagged_control_warm_cold_equal() {
    on_main(|| {
        check_shape(
            0x471C_0500,
            &tree_flex_column_gap_pad(false),
            40.0,
            95.0,
            "control/unflagged",
        );
    });
}

// ── Fixture premise: the flagged shape is NON-DEFAULT (non-vacuity of the
//    fix path) — the interior would DIFFER under a default-Row inner root ──

/// Proves the (a) probe shape genuinely EXERCISES the container context: the
/// boundary's first interior child (a Column with padding 10) must sit at
/// x≈10, y≈10 — NOT at the origin a padding-less default-Row inner root would
/// give. If this ever reads ≈(0,0) the fixture has degenerated to the blind-spot
/// shape and no longer gates F1-G.
#[test]
fn probe_shape_is_non_default_container_context() {
    on_main(|| {
        let warm = warm_geometry(0x471C_0600, &tree_flex_column_gap_pad(true), 40.0, 95.0);
        let inner0 = warm
            .iter()
            .find(|(n, _)| n == "Inner0")
            .and_then(|(_, r)| *r)
            .expect("Inner0 has a rect");
        // Column with padding 10 → first child at (pad_left, pad_top) = (10, 10),
        // width = its content (40), NOT stretched to the padded content width.
        assert!(
            approx(inner0[0], 10.0) && approx(inner0[1], 10.0),
            "NON-VACUITY: Inner0 must sit at ≈(10,10) under the padded Column, got {inner0:?}. If \
             it is at the origin the inner root fell back to the default padding-less Row — the \
             F1-G fix is not engaged (or the fixture degenerated to the blind-spot shape)."
        );
        // Inner0 is the ContentLeaf edited to 95 → width 95 under `align: Start`
        // (NOT stretched to the padded content width the default `align_items:
        // Stretch` would give).
        assert!(
            approx(inner0[2], 95.0),
            "NON-VACUITY: Inner0 width must be its content 95 under `align: Start` (NOT stretched \
             to the padded content width the default `align_items: Stretch` would give), got \
             {inner0:?}."
        );
    });
}
